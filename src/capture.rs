//! Captura de tráfego via `tcpdump` + dissecação com `etherparse`.
//!
//! Captura exige privilégio (root ou CAP_NET_RAW). O fluxo é: tcpdump grava um pcap,
//! que é lido e agregado por MAC em "top talkers".

use std::collections::BTreeMap;
use std::process::Stdio;
use std::time::SystemTime;

use etherparse::{LinkSlice, NetSlice, SlicedPacket};
use serde::Serialize;
use tokio::process::Command;

/// Um emissor agregado: MAC, IP, bytes e pacotes.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Flow {
    pub mac: String,
    pub ip: String,
    pub bytes: u64,
    pub packets: u32,
}

/// Captura `count` pacotes na interface e devolve os maiores emissores por MAC.
pub async fn top_talkers(iface: &str, count: u32) -> Result<Vec<Flow>, String> {
    let dir = scratch_dir();
    let file = dir.join("capture.pcap");
    let path = file.to_str().unwrap_or_default();

    let output = Command::new("tcpdump")
        .args(["-i", iface, "-c", &count.to_string(), "-w", path])
        .env_clear()
        .env("LC_ALL", "C")
        .env("PATH", "/usr/bin:/bin:/usr/sbin:/sbin")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .await
        .map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                "tcpdump não encontrado. Instale: sudo apt install tcpdump".to_string()
            } else if e.kind() == std::io::ErrorKind::PermissionDenied {
                "tcpdump sem permissão de captura. Rode `minerouter setup` (pede a senha do sudo).".to_string()
            } else {
                format!("tcpdump falhou: {e}")
            }
        })?;

    if !output.status.success() {
        let detail = String::from_utf8_lossy(&output.stderr).trim().to_string();
        let hint = if detail.contains("You don't have permission") || detail.contains("Operation not permitted") {
            " — rode `minerouter setup` (pede a senha do sudo)."
        } else {
            ""
        };
        return Err(format!("tcpdump falhou: {detail}{hint}"));
    }

    let bytes = std::fs::read(&file).unwrap_or_default();
    let _ = std::fs::remove_dir_all(&dir);
    Ok(aggregate(parse_pcap(&bytes)))
}

fn aggregate(packets: Vec<(String, String, u32)>) -> Vec<Flow> {
    let mut map: BTreeMap<String, Flow> = BTreeMap::new();
    for (mac, ip, len) in packets {
        let entry = map.entry(mac.clone()).or_insert_with(|| Flow { mac, ip: String::new(), bytes: 0, packets: 0 });
        if entry.ip.is_empty() && !ip.is_empty() {
            entry.ip = ip;
        }
        entry.bytes += u64::from(len);
        entry.packets += 1;
    }
    let mut flows: Vec<Flow> = map.into_values().collect();
    flows.sort_by_key(|flow| std::cmp::Reverse(flow.bytes));
    flows
}

/// Lê um pcap e devolve (mac, ip, bytes) por pacote, da origem de cada frame.
fn parse_pcap(bytes: &[u8]) -> Vec<(String, String, u32)> {
    let little = match bytes.get(0..4) {
        Some([0xd4, 0xc3, 0xb2, 0xa1]) | Some([0x4d, 0x3c, 0xb2, 0xa1]) => true,
        Some([0xa1, 0xb2, 0xc3, 0xd4]) | Some([0xa1, 0xb2, 0x3c, 0x4d]) => false,
        _ => return Vec::new(),
    };
    let read_u32 = |buf: &[u8], i: usize| {
        let chunk = [buf[i], buf[i + 1], buf[i + 2], buf[i + 3]];
        if little { u32::from_le_bytes(chunk) } else { u32::from_be_bytes(chunk) }
    };

    let mut packets = Vec::new();
    let mut offset = 24; // cabeçalho global do pcap
    while offset + 16 <= bytes.len() {
        let incl_len = read_u32(bytes, offset + 8) as usize;
        let start = offset + 16;
        let end = (start + incl_len).min(bytes.len());
        if let Some((mac, ip)) = frame_source(&bytes[start..end]) {
            packets.push((mac, ip, (end - start) as u32));
        }
        offset = start + incl_len;
    }
    packets
}

fn frame_source(data: &[u8]) -> Option<(String, String)> {
    let packet = SlicedPacket::from_ethernet(data).ok()?;
    let mac = match packet.link {
        Some(LinkSlice::Ethernet2(eth)) => format_mac(&eth.source()),
        _ => return None,
    };
    let ip = match packet.net {
        Some(NetSlice::Ipv4(ip)) => ip.header().source_addr().to_string(),
        Some(NetSlice::Ipv6(ip)) => ip.header().source_addr().to_string(),
        _ => String::new(),
    };
    Some((mac, ip))
}

fn format_mac(mac: &[u8; 6]) -> String {
    mac.iter().map(|byte| format!("{byte:02x}")).collect::<Vec<_>>().join(":")
}

fn scratch_dir() -> std::path::PathBuf {
    let nanos = SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos();
    let dir = std::env::temp_dir().join(format!("minerouter-capture-{}-{nanos}", std::process::id()));
    std::fs::create_dir_all(&dir).ok();
    dir
}

#[cfg(test)]
mod tests {
    use super::*;
    use etherparse::PacketBuilder;

    #[test]
    fn dissects_ethernet_ipv4() {
        let builder = PacketBuilder::ethernet2(
            [0xaa, 0xbb, 0xcc, 0x00, 0x00, 0x01], // origem
            [0x00, 0x11, 0x22, 0x33, 0x44, 0x55], // destino
        )
        .ipv4([192, 168, 18, 20], [10, 0, 0, 1], 20)
        .udp(4000, 53);
        let mut frame = Vec::new();
        builder.write_to_vec(&mut frame, &[1u8, 2, 3, 4]).unwrap();
        assert_eq!(frame_source(&frame), Some(("aa:bb:cc:00:00:01".into(), "192.168.18.20".into())));
    }

    #[test]
    fn aggregates_by_mac() {
        let packets = vec![
            ("aa".into(), "10.0.0.1".into(), 100),
            ("aa".into(), "10.0.0.1".into(), 50),
            ("bb".into(), "10.0.0.2".into(), 30),
        ];
        let flows = aggregate(packets);
        assert_eq!(flows.len(), 2);
        assert_eq!(flows[0].mac, "aa"); // maior primeiro
        assert_eq!(flows[0].bytes, 150);
        assert_eq!(flows[0].packets, 2);
    }

    #[test]
    fn rejects_unknown_pcap() {
        assert!(parse_pcap(&[0u8; 32]).is_empty());
    }
}

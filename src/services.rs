//! Descoberta de serviços: mDNS (DNS-SD) e SSDP (UPnP).
//!
//! O nome que o dispositivo se anuncia (ex.: `tasmota-cozinha`) é a pista mais forte para
//! identificar o que é — melhor que o fabricante do chip.

use std::collections::BTreeMap;
use std::time::Duration;

use mdns_sd::{ServiceDaemon, ServiceEvent};
use serde::Serialize;
use tokio::net::UdpSocket;

/// Um serviço mDNS resolvido.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Service {
    pub host: String,
    pub ip: String,
    pub service: String,
}

/// Um dispositivo UPnP/SSDP.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct SsdpDevice {
    pub location: String,
    pub server: String,
    pub st: String,
}

const MDNS_TYPES: [&str; 7] = [
    "_tasmota._tcp.local.",
    "_esphomelib._tcp.local.",
    "_http._tcp.local.",
    "_printer._tcp.local.",
    "_airplay._tcp.local.",
    "_workstation._tcp.local.",
    "_smb._tcp.local.",
];

/// Procura serviços mDNS por `seconds` segundos.
pub async fn discover_services(seconds: u64) -> Vec<Service> {
    let Ok(daemon) = ServiceDaemon::new() else { return Vec::new() };
    let receivers: Vec<_> = MDNS_TYPES.iter().filter_map(|t| daemon.browse(t).ok()).collect();
    if receivers.is_empty() {
        let _ = daemon.shutdown();
        return Vec::new();
    }

    let deadline = tokio::time::Instant::now() + Duration::from_secs(seconds);
    let mut seen: BTreeMap<String, Service> = BTreeMap::new();
    loop {
        let mut got = false;
        for receiver in &receivers {
            while let Ok(event) = receiver.try_recv() {
                got = true;
                if let ServiceEvent::ServiceResolved(info) = event {
                    let Some(ip) = info.get_addresses_v4().iter().next().map(|i| i.to_string()) else { continue };
                    let host = info.get_hostname().trim_end_matches('.').to_string();
                    let service = service_type(info.get_fullname());
                    seen.entry(ip.clone()).or_insert(Service { host, ip, service });
                }
            }
        }
        if tokio::time::Instant::now() >= deadline {
            break;
        }
        if !got {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }
    let _ = daemon.shutdown();
    seen.into_values().collect()
}

fn service_type(fullname: &str) -> String {
    fullname.find('_').map(|i| fullname[i..].trim_end_matches('.').to_string()).unwrap_or_default()
}

/// Manda um M-SEARCH SSDP e coleta respostas por `seconds` segundos.
pub async fn ssdp_discover(seconds: u64) -> Vec<SsdpDevice> {
    let Ok(socket) = UdpSocket::bind("0.0.0.0:0").await else { return Vec::new() };
    let _ = socket.set_multicast_loop_v4(true);
    let request =
        "M-SEARCH * HTTP/1.1\r\nHOST: 239.255.255.250:1900\r\nMAN: \"ssdp:discover\"\r\nMX: 1\r\nST: ssdp:all\r\n\r\n";
    let _ = socket.send_to(request.as_bytes(), "239.255.255.250:1900").await;

    let deadline = tokio::time::Instant::now() + Duration::from_secs(seconds);
    let mut devices = Vec::new();
    let mut buffer = [0u8; 4096];
    while tokio::time::Instant::now() < deadline {
        let read = tokio::time::timeout(Duration::from_millis(500), socket.recv_from(&mut buffer)).await;
        if let Ok(Ok((n, _))) = read
            && let Some(device) = parse_ssdp(&String::from_utf8_lossy(&buffer[..n]))
        {
            devices.push(device);
        }
    }
    devices.sort_by(|a, b| a.location.cmp(&b.location));
    devices.dedup_by(|a, b| a.location == b.location);
    devices
}

/// Extrai LOCATION, SERVER e ST de uma resposta SSDP.
fn parse_ssdp(response: &str) -> Option<SsdpDevice> {
    if !response.starts_with("HTTP/1.1 200") {
        return None;
    }
    let header = |name: &str| {
        response
            .lines()
            .find_map(|line| line.split_once(':').filter(|(key, _)| key.eq_ignore_ascii_case(name)).map(|(_, v)| v.trim().to_string()))
    };
    Some(SsdpDevice {
        location: header("LOCATION")?,
        server: header("SERVER").unwrap_or_default(),
        st: header("ST").unwrap_or_default(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_service_type() {
        assert_eq!(service_type("cozinha._tasmota._tcp.local."), "_tasmota._tcp.local");
    }

    #[test]
    fn parses_ssdp() {
        let response = "HTTP/1.1 200 OK\r\nLOCATION: http://192.168.18.1:5000/rootDesc.xml\r\nSERVER: Linux/2.6 UPnP/1.0\r\nST: upnp:rootdevice\r\nUSN: uuid:x::upnp:rootdevice\r\n";
        let device = parse_ssdp(response).unwrap();
        assert_eq!(device.location, "http://192.168.18.1:5000/rootDesc.xml");
        assert_eq!(device.server, "Linux/2.6 UPnP/1.0");
        assert!(parse_ssdp("não é resposta").is_none());
    }
}

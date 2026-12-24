//! Descoberta de rede: quem está na sub-rede local e o que cada host expõe.
//!
//! Fontes, da mais barata à mais cara: tabela ARP (passiva), ping sweep (ativa) e
//! varredura de portas. O lookup de fabricante reaproveita `oui::vendor`.

use std::collections::BTreeMap;
use std::process::Stdio;
use std::time::Duration;

use serde::Serialize;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::process::Command;
use tokio::sync::Semaphore;

use crate::net::default_gateway;
use crate::oui;

/// Portas comuns de roteador/IoT, usadas quando o chamador não informa.
pub const COMMON_PORTS: [u16; 13] =
    [22, 23, 53, 80, 443, 161, 1900, 5353, 7547, 8080, 8443, 5000, 8291];

/// Um host da rede local.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Host {
    pub ip: String,
    pub mac: Option<String>,
    pub vendor: Option<String>,
}

/// Pares (ip, mac) da tabela ARP. No Linux lê `/proc/net/arp`; senão usa `arp -a`.
pub async fn arp_table() -> Vec<(String, String)> {
    if let Ok(table) = std::fs::read_to_string("/proc/net/arp") {
        return parse_proc_arp(&table);
    }
    let output = Command::new("arp")
        .args(["-a"])
        .env_clear()
        .env("LC_ALL", "C")
        .env("PATH", "/usr/bin:/bin:/usr/sbin:/sbin")
        .output()
        .await;
    match output {
        Ok(out) => parse_arp_a(&String::from_utf8_lossy(&out.stdout)),
        Err(_) => Vec::new(),
    }
}

/// `IP address  HW type  Flags  HW address  Mask  Device`
fn parse_proc_arp(table: &str) -> Vec<(String, String)> {
    table
        .lines()
        .skip(1)
        .filter_map(|line| {
            let fields: Vec<&str> = line.split_whitespace().collect();
            if fields.len() < 4 || fields[2] != "0x2" {
                return None; // só entradas completas
            }
            let mac = fields[3].to_lowercase();
            if mac == "00:00:00:00:00:00" {
                return None;
            }
            Some((fields[0].to_string(), mac))
        })
        .collect()
}

/// `? (192.168.18.1) at aa:bb:cc:dd:ee:ff on en0 ...`
fn parse_arp_a(output: &str) -> Vec<(String, String)> {
    output
        .lines()
        .filter_map(|line| {
            let ip = line.split(['(', ')']).nth(1)?;
            let mac = line.split(" at ").nth(1)?.split_whitespace().next()?;
            Some((ip.to_string(), mac.to_lowercase()))
        })
        .collect()
}

/// Os três primeiros octetos do gateway (`192.168.18.1` → `192.168.18`).
pub fn gateway_prefix() -> Option<String> {
    let gateway = default_gateway();
    let mut parts: Vec<&str> = gateway.split('.').collect();
    if parts.len() != 4 {
        return None;
    }
    parts.pop();
    Some(parts.join("."))
}

/// IPs vivos entre uma lista, com ping de 1 pacote e concorrência limitada.
async fn ping_hosts(ips: &[String]) -> Vec<String> {
    let semaphore = std::sync::Arc::new(Semaphore::new(32));
    let mut tasks = Vec::with_capacity(ips.len());
    for ip in ips {
        let ip = ip.clone();
        let permit = semaphore.clone();
        tasks.push(tokio::spawn(async move {
            let _guard = permit.acquire_owned().await;
            is_alive(&ip).await.then_some(ip)
        }));
    }
    let mut alive = Vec::new();
    for task in tasks {
        if let Ok(Some(ip)) = task.await {
            alive.push(ip);
        }
    }
    alive
}

/// IPs vivos num /24, com ping de 1 pacote e concorrência limitada.
pub async fn ping_sweep(prefix: &str) -> Vec<String> {
    let ips: Vec<String> = (1..=254u16).map(|last| format!("{prefix}.{last}")).collect();
    ping_hosts(&ips).await
}

/// IPs vivos num CIDR (ex.: `192.168.1.0/24`), com ping de 1 pacote.
pub async fn ping_sweep_cidr(cidr: &str) -> Result<Vec<String>, String> {
    Ok(ping_hosts(&cidr_hosts(cidr)?).await)
}

/// Enumera os IPs de um CIDR IPv4, de /24 a /32 (limitado a 256 hosts).
pub fn cidr_hosts(cidr: &str) -> Result<Vec<String>, String> {
    let (ip, prefix) = cidr.split_once('/').ok_or("CIDR inválido (ex.: 192.168.1.0/24)")?;
    let prefix: u32 = prefix.parse().map_err(|_| "prefixo inválido")?;
    if !(24..=32).contains(&prefix) {
        return Err("suporte a /24 até /32 (a varredura é limitada a 256 hosts)".into());
    }
    if prefix == 32 {
        return Ok(vec![ip.to_string()]);
    }
    let octets: Vec<u32> = ip.split('.').map(str::parse).collect::<Result<_, _>>().map_err(|_| "IP inválido")?;
    if octets.len() != 4 || octets.iter().any(|o| *o > 255) {
        return Err("IP inválido".into());
    }
    let base = (octets[0] << 24) | (octets[1] << 16) | (octets[2] << 8) | octets[3];
    let host_bits = 32 - prefix;
    let network = base & (u32::MAX << host_bits);
    let total = 1u32 << host_bits;
    let mut hosts = Vec::with_capacity((total - 2) as usize);
    for i in 1..total - 1 {
        let addr = network.wrapping_add(i);
        hosts.push(format!("{}.{}.{}.{}", (addr >> 24) & 0xff, (addr >> 16) & 0xff, (addr >> 8) & 0xff, addr & 0xff));
    }
    Ok(hosts)
}

async fn is_alive(ip: &str) -> bool {
    let wait = if cfg!(target_os = "macos") { "1000" } else { "1" };
    let status = Command::new("ping")
        .args(["-n", "-c", "1", "-W", wait, ip])
        .env_clear()
        .env("LC_ALL", "C")
        .env("PATH", "/usr/bin:/bin:/usr/sbin:/sbin")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .status()
        .await;
    matches!(status, Ok(status) if status.success())
}

/// Hosts da rede: tabela ARP enriquecida com fabricante + quem o ping sweep acha.
pub async fn discover_hosts() -> Vec<Host> {
    let mut hosts: BTreeMap<String, Host> = BTreeMap::new();
    for (ip, mac) in arp_table().await {
        let vendor = oui::vendor(&mac);
        hosts.insert(ip.clone(), Host { ip, mac: Some(mac), vendor });
    }
    if let Some(prefix) = gateway_prefix() {
        for ip in ping_sweep(&prefix).await {
            hosts.entry(ip.clone()).or_insert_with(|| Host { ip, mac: None, vendor: None });
        }
    }
    let mut out: Vec<Host> = hosts.into_values().collect();
    out.sort_by_key(numeric_ip);
    out
}

fn numeric_ip(host: &Host) -> Vec<u32> {
    host.ip.split('.').filter_map(|octet| octet.parse().ok()).collect()
}

/// Portas abertas de um host, via TCP connect em paralelo.
pub async fn scan_ports(host: &str, ports: &[u16]) -> Vec<u16> {
    let mut tasks = Vec::with_capacity(ports.len());
    for &port in ports {
        let host = host.to_string();
        tasks.push(tokio::spawn(async move { port_open(&host, port).await.then_some(port) }));
    }
    let mut open = Vec::new();
    for task in tasks {
        if let Ok(Some(port)) = task.await {
            open.push(port);
        }
    }
    open.sort_unstable();
    open
}

async fn port_open(host: &str, port: u16) -> bool {
    let address = format!("{host}:{port}");
    tokio::time::timeout(Duration::from_millis(600), tokio::net::TcpStream::connect(&address))
        .await
        .map(|result| result.is_ok())
        .unwrap_or(false)
}

/// Primeira linha que um serviço responde ao conectar (SSH/FTP/SMTP) ou a um GET (HTTP).
pub async fn banner(host: &str, port: u16) -> Option<String> {
    let address = format!("{host}:{port}");
    let mut stream =
        tokio::time::timeout(Duration::from_secs(2), tokio::net::TcpStream::connect(&address)).await.ok()?.ok()?;
    if matches!(port, 80 | 443 | 8000 | 8080 | 8443) {
        let _ = stream.write_all(b"GET / HTTP/1.0\r\nHost: minerouter\r\n\r\n").await;
    }
    let mut buffer = [0u8; 1024];
    let read = tokio::time::timeout(Duration::from_secs(2), stream.read(&mut buffer)).await.ok()?;
    let n = read.ok()?;
    if n == 0 {
        return None;
    }
    let text = String::from_utf8_lossy(&buffer[..n]);
    Some(text.lines().find(|line| !line.is_empty())?.trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_proc_arp() {
        let table = "IP address       HW type     Flags       HW address            Mask     Device\n\
                     192.168.18.1     0x1         0x2         aa:bb:cc:00:00:01     *        eth0\n\
                     192.168.18.20    0x1         0x0         00:00:00:00:00:00     *        eth0\n";
        assert_eq!(parse_proc_arp(table), [("192.168.18.1".into(), "aa:bb:cc:00:00:01".into())]);
    }

    #[test]
    fn parses_arp_a() {
        let output = "? (192.168.18.1) at AA:BB:CC:00:00:01 on eth0 ifscope [ethernet]\n\
                      ? (192.168.18.20) at bb:cc:dd:00:00:02 on eth0 ifscope [ethernet]\n";
        assert_eq!(
            parse_arp_a(output),
            [
                ("192.168.18.1".into(), "aa:bb:cc:00:00:01".into()),
                ("192.168.18.20".into(), "bb:cc:dd:00:00:02".into())
            ]
        );
    }

    #[test]
    fn sorts_hosts_by_numeric_ip() {
        let mut hosts = [
            Host { ip: "192.168.18.10".into(), ..Host::default() },
            Host { ip: "192.168.18.2".into(), ..Host::default() },
        ];
        hosts.sort_by_key(numeric_ip);
        assert_eq!(hosts[0].ip, "192.168.18.2");
    }

    #[test]
    fn enumerates_cidr_hosts() {
        let hosts = cidr_hosts("192.168.1.0/24").unwrap();
        assert_eq!(hosts.len(), 254);
        assert_eq!(hosts.first().unwrap(), "192.168.1.1");
        assert_eq!(hosts.last().unwrap(), "192.168.1.254");
        assert_eq!(cidr_hosts("10.0.0.5/32").unwrap(), ["10.0.0.5"]);
        assert!(cidr_hosts("10.0.0.0/8").is_err());
        assert!(cidr_hosts("não é cidr").is_err());
    }
}

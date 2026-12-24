use std::process::Stdio;
use std::sync::LazyLock;

use regex::Regex;
use serde::Serialize;
use tokio::process::Command;

const FALLBACK_GATEWAY: &str = "192.168.18.1";

/// Uma rota do sistema.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Route {
    pub destination: String,
    pub gateway: String,
    pub interface: String,
}

/// Tabela de rotas (`/proc/net/route`): revela sub-redes alcançáveis além da local.
pub fn routing_table() -> Vec<Route> {
    std::fs::read_to_string("/proc/net/route").ok().map(|table| parse_routes(&table)).unwrap_or_default()
}

fn parse_routes(table: &str) -> Vec<Route> {
    table
        .lines()
        .skip(1)
        .filter_map(|line| {
            let fields: Vec<&str> = line.split_whitespace().collect();
            if fields.len() < 3 {
                return None;
            }
            Some(Route {
                interface: fields[0].to_string(),
                destination: hex_to_ip(fields[1]),
                gateway: hex_to_ip(fields[2]),
            })
        })
        .collect()
}

/// O kernel imprime o endereço como inteiro na ordem de bytes da máquina.
fn hex_to_ip(hex: &str) -> String {
    let raw = u32::from_str_radix(hex, 16).unwrap_or(0);
    std::net::Ipv4Addr::from(raw.to_ne_bytes()).to_string()
}

/// IP local da rede (o que o celular alcança), via um UDP connect à internet.
pub fn local_ip() -> Option<String> {
    let socket = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("8.8.8.8:80").ok()?;
    socket.local_addr().ok().map(|addr| addr.ip().to_string())
}

pub fn default_gateway() -> String {
    std::fs::read_to_string("/proc/net/route")
        .ok()
        .and_then(|table| parse_gateway(&table))
        .unwrap_or_else(|| FALLBACK_GATEWAY.into())
}

/// Interface da rota padrão (ex.: `eth0`), lida de `/proc/net/route`.
pub fn default_interface() -> Option<String> {
    std::fs::read_to_string("/proc/net/route").ok().and_then(|table| parse_interface(&table))
}

fn parse_interface(table: &str) -> Option<String> {
    table.lines().skip(1).find_map(|line| {
        let mut fields = line.split_whitespace();
        let iface = fields.next()?;
        (fields.next()? == "00000000").then(|| iface.to_string())
    })
}

fn parse_gateway(table: &str) -> Option<String> {
    table.lines().skip(1).find_map(|line| {
        let mut fields = line.split_whitespace().skip(1);
        if fields.next()? != "00000000" {
            return None;
        }
        // O kernel imprime o endereço como inteiro na ordem de bytes da máquina.
        let raw = u32::from_str_radix(fields.next()?, 16).ok()?;
        Some(std::net::Ipv4Addr::from(raw.to_ne_bytes()).to_string())
    })
}

/// Mede perda e latência deste computador até o aparelho.
pub async fn ping(ip: &str) -> String {
    // O macOS conta a espera em milissegundos; o Linux, em segundos.
    let wait = if cfg!(target_os = "macos") { "1000" } else { "1" };
    let output = Command::new("ping")
        .args(["-n", "-c", "5", "-i", "0.3", "-W", wait, ip])
        .env_clear()
        .env("LC_ALL", "C")
        .env("PATH", "/usr/bin:/bin:/usr/sbin:/sbin")
        .stdin(Stdio::null())
        .kill_on_drop(true)
        .output()
        .await;
    match output {
        Ok(out) => summarize_ping(&String::from_utf8_lossy(&out.stdout)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => "comando ping não encontrado".into(),
        Err(e) => format!("ping falhou: {e}"),
    }
}

fn summarize_ping(output: &str) -> String {
    static LOSS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"([\d.]+)% packet loss").unwrap());
    static RTT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"= [\d.]+/([\d.]+)/([\d.]+)").unwrap());
    let Some(loss) = LOSS.captures(output) else {
        return "ping falhou".into();
    };
    let Some(rtt) = RTT.captures(output) else {
        return "sem resposta (pode estar desligado ou ignorar ping)".into();
    };
    let ms = |i: usize| rtt[i].parse::<f64>().unwrap_or_default();
    format!("perda {}%, média {:.0} ms, pico {:.0} ms", &loss[1], ms(1), ms(2))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn summarizes_ping() {
        let out = "5 packets transmitted, 5 received, 0% packet loss\n\
                   rtt min/avg/max/mdev = 3.9/487.0/1065.3/388.7 ms";
        assert_eq!(summarize_ping(out), "perda 0%, média 487 ms, pico 1065 ms");
        assert!(summarize_ping("100% packet loss").contains("sem resposta"));
        assert_eq!(summarize_ping(""), "ping falhou");
    }

    #[test]
    #[cfg(target_endian = "little")]
    fn reads_gateway_from_route_table() {
        let table = "Iface Destination Gateway Flags\n\
                     eth0 0012A8C0 00000000 0001\n\
                     eth0 00000000 0112A8C0 0003\n";
        assert_eq!(parse_gateway(table).as_deref(), Some("192.168.18.1"));
        assert_eq!(parse_gateway("Iface\n"), None);
    }

    #[test]
    fn reads_default_interface() {
        let table = "Iface Destination Gateway Flags\n\
                     eth0 00000000 0112A8C0 0003\n\
                     eth1 0A000000 00000000 0001\n";
        assert_eq!(parse_interface(table).as_deref(), Some("eth0"));
        assert_eq!(parse_interface("Iface\n"), None);
    }

    #[test]
    #[cfg(target_endian = "little")]
    fn parses_routes() {
        let table = "Iface Destination Gateway Flags\n\
                     eth0 00000000 0112A8C0 0003\n\
                     eth0 0012A8C0 00000000 0001\n";
        let routes = parse_routes(table);
        assert_eq!(routes.len(), 2);
        assert_eq!((routes[0].destination.as_str(), routes[0].gateway.as_str()), ("0.0.0.0", "192.168.18.1"));
        assert_eq!(routes[1].destination, "192.168.18.0");
    }
}

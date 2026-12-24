# 01 — Reconhecimento de rede

Saber o que existe na rede antes de qualquer ação. Três fases: descoberta de hosts, varredura
de portas e fingerprint de serviço/sistema.

## Descoberta de hosts

A rede local é o caso do `minerouter`: já estamos dentro dela. O roteador dá a lista de
aparelhos, mas dá para confirmar e achar o que ele não mostra.

| Método | Camada | O que revela | Limite |
| --- | --- | --- | --- |
| ARP request (broadcast) | Enlace | MAC + IP de quem responde | Só a sub-rede local, não atravessa roteador |
| ICMP echo/ping sweep | Rede | Hosts vivos | Firewall pode bloquear |
| TCP SYN em portas comuns | Transporte | Hosts vivos (mesmo sem ping) | Mais barulhento |
| UDP em portas fechadas | Transporte | Resposta ICMP unreachable = host vivo | Inconstante |
| mDNS/SSDP (multicast) | Aplicação | Impressoras, TVs, IoT | Passivo, sem tocar em ninguém |

A tabela ARP do próprio sistema (`/proc/net/arp` no Linux, `arp -a`) já é uma descoberta
passiva gratuita. O `net.rs` atual já lê `/proc/net/route` para o gateway; o mesmo estilo serve
para ler a tabela ARP.

**Referências**: `arp-scan -l`, `netdiscover -r 192.168.0.0/24`, `nmap -sn 192.168.0.0/24`,
`fping -ag 192.168.0.0/24`.

## Varredura de portas

Mapeia serviços. Os tipos e o trade-off:

| Tipo | Como | Vantagem | Desvantagem |
| --- | --- | --- | --- |
| TCP SYN (half-open) | Envia SYN, lê SYN-ACK/RST | Rápido, deixa menos rastro | Precisa de socket cru (root no Linux) |
| TCP connect | `connect()` completo | Não precisa de privilégio | Deixa conexão no log do alvo |
| UDP | Envia pacote, espera ICMP/eco | Acha DNS, SNMP, NTP, DHCP | Lento e incerto |
| ACK/FIN/Xmas | Flags fora do padrão | Burlar firewall simples, fingerprint | Menos confiável |

Estados que importam: `open`, `closed`, `filtered` (sem resposta), `open|filtered` (UDP).

**Portas de roteador/IoT que quase sempre aparecem**: 22 (SSH), 23 (Telnet), 53 (DNS),
80/443 (HTTP/S), 161/162 (SNMP), 1900 (UPnP SSDP), 5353 (mDNS), 7547 (TR-069 CWMP),
8080/8443 (painel alternativo), 5000 (UPnP SOAP), 8291 (MikroTik).

**Referências**: `nmap -sS -p- --min-rate 1000`, `masscan -p1-65535 --rate 10000`,
`rustscan -a <alvo> -- -sV`.

## Fingerprint de serviço e sistema

- **Banner grabbing**: conectar e ler a primeira linha. `nc <ip> <porta>`, ou HTTP via
  `curl -I`. O painel do Huawei no `client.rs` é exatamente isso: uma página ASP com versão.
- **Versão de serviço**: `nmap -sV` casa o banner com assinaturas conhecidas.
- **OS fingerprint**: TTL inicial (64 Linux/BSD, 128 Windows, 255 equipamentos de rede),
  tamanho de janela TCP, ordem e presença de opções TCP. `nmap -O`.
- **SNMP public**: responde a `system.sysDescr.0` com modelo e firmware.

## Como isso entra no minerouter

- TUI: aba nova de varredura, tabela host/porta/serviço.
- MCP: ferramentas `discover_hosts`, `scan_ports(host, ports, method)`, `banner(host, port)`.
- Rust: `pnet` para ARP/SYN crus, `tokio` para scan connect em paralelo, `mdns-sd` para
  descoberta passiva de serviços. Reaproveitar `normalize_mac` e o padrão de `net.rs`
  (ler `/proc` em vez de reinventar).

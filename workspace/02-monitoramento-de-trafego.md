# 02 — Monitoramento de tráfego

Ver o que passa na rede sem alterar nada (passivo) e também de forma ativa quando o alvo não
expõe tráfego naturalmente.

## Captura passiva

O computador, em modo promíscuo, lê todo quadro que chega à interface, não só os endereçados
a ele. Numa rede com switch, por padrão cada porta só recebe o tráfego do próprio aparelho;
para enxergar o resto existem três caminhos:

| Caminho | Como | Privilégio |
| --- | --- | --- |
| Mirror/SPAN | O switch copia portas para uma porta de monitoração | Config no switch |
| Hub / rede Wi-Fi aberta | Todo o tráfego chega a todos | Nenhum (meio compartilhado) |
| ARP spoofing | Convencer os dois lados de que você é o outro | Ativo, é MITM (ver 03) |

A biblioteca de captura universal é a **libpcap** (`tcpdump` e o Wireshark usam). Em Rust:
`pcap` (binding) ou `pnet_datalink`. Filtro no estilo BPF (`tcp port 80`) reduz o volume antes
de processar.

**Referências**: `tcpdump -i eth0 -n`, `tshark -i eth0 -Y "http.request"`,
`tcpdump -w captura.pcap host 192.168.0.10`.

## Dissecação de protocolos

Depois de capturar, interpretar. Camadas em ordem: Ethernet → IPv4/IPv6 → TCP/UDP → aplicação.

| Protocolo | Porta | O que dá para extrair |
| --- | --- | --- |
| ARP | — | Pares MAC↔IP, movimentação na rede |
| DNS | 53 | Domínios consultados, cache poisoning |
| DHCP | 67/68 | Quem entra na rede, lease, gateway |
| HTTP | 80 | URLs, cabeçalhos, credenciais em claro, cookies |
| mDNS/SSDP | 5353/1900 | Nomes e serviços anunciados (impressoras, TVs) |
| NBNS/LLMNR | 137/5355 | Nomes Windows, alvo de poisoning |
| FTP/Telnet/SNMP | 21/23/161 | Credenciais e community strings em claro |
| TLS | 443 | Só SNI (nome do servidor) e metadados, sem conteúdo |

Em Rust, `etherparse` separa os cabeçalhos; para HTTP/DNS simples o parse é manual. Para algo
mais completo há `pnet` + `pcap` montando um mini-Wireshark.

## Fluxos e telemetria (sem capturar pacote)

Quando capturar pacote é demais, usar contadores e fluxos que o próprio equipamento já produz.

| Fonte | Protocolo | O que dá |
| --- | --- | --- |
| NetFlow/IPFIX | UDP 2055/4739 | Quem falou com quem, bytes, porta, por fluxo |
| sFlow | UDP 6343 | Amostra de pacotes + contadores |
| SNMP | UDP 161 | Tráfego por interface (IF-MIB), CPU, memória |

O roteador doméstico raramente expõe NetFlow, mas o SNMP costuma existir. Para o `minerouter`,
SNMP é o caminho mais direto de "monitorar tráfego" sem sniffing: ler `ifInOctets`/`ifOutOctets`
periodicamente e derivar taxa.

## Métricas úteis para a TUI

- **Vazão por aparelho**: bytes/s por MAC/IP, via SNMP por porta ou NetFlow.
- **Top talkers**: quem mais consome, para achar streaming, uploads anormais ou exfiltração.
- **Conexões ativas**: via `conntrack` no roteador (se SSH/root) ou `/proc/net/tcp` local.
- **Anomalias**: pico noturno, DNS para domínios estranhos, saída de dados sem entrada.

## Como isso entra no minerouter

- TUI: aba "Tráfego" com vazão por aparelho (gráfico sparkline no ratatui) e top talkers.
- MCP: `capture_packets(iface, filter, seconds)`, `traffic_stats()`, `snmp_get(oid)`.
- Rust: `pcap` para captura, `etherparse` para dissecação, crate `snmp` (ou `snmp_api`) para
  polling. Salvar capturas em `/tmp` ou na pasta ignorada pelo `.gitignore` do `workspace/`.

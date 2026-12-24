# Levantamento — rede ofensiva, monitoramento e extração de dados

Ponto de partida para estender o `minerouter` de um controle de admin (um Huawei) para uma
ferramenta de teste de segurança e monitoramento das redes em que o computador está.

Cada arquivo condensa um domínio. O último mapeia tudo para a arquitetura atual (TUI + MCP).

## Mapa

| Arquivo | Domínio |
| --- | --- |
| [01-reconhecimento.md](01-reconhecimento.md) | Descoberta de hosts, varredura de portas, fingerprint |
| [02-monitoramento-de-trafego.md](02-monitoramento-de-trafego.md) | Captura passiva, dissecação de protocolos, fluxos (NetFlow/SNMP) |
| [03-mitm-e-ataques-de-rede.md](03-mitm-e-ataques-de-rede.md) | MITM, ARP/DNS/DHCP spoofing, saltos de VLAN |
| [04-wireless.md](04-wireless.md) | Modo monitor, deauth, handshake WPA2/PMKID, rogue AP |
| [05-extracao-de-dados.md](05-extracao-de-dados.md) | Colheita de credenciais, análise de PCAP, exfiltração |
| [06-roteadores-e-protocolos.md](06-roteadores-e-protocolos.md) | TR-069, SNMP, UPnP, mDNS e outros acessos a roteadores |
| [07-arquitetura-da-solucao.md](07-arquitetura-da-solucao.md) | Como isso vira código no minerouter (TUI + MCP) |
| [08-plano-de-implementacao.md](08-plano-de-implementacao.md) | Fases de implementação, fluxo da TUI, worktrees |
| [09-ataques-de-senha.md](09-ataques-de-senha.md) | Força bruta online, quebra offline, geração de wordlist |
| [10-acesso-remoto.md](10-acesso-remoto.md) | Acesso pelo celular: túnel + token, MCP over HTTP |
| [11-identificacao-de-aparelhos.md](11-identificacao-de-aparelhos.md) | Fabricante pelo MAC (OUI), reverse DNS, mDNS |

## Superfície de ataque → técnica → ferramenta de referência

| Superfície | Técnica | Referência de mercado | Crate Rust |
| --- | --- | --- | --- |
| Rede local | Descoberta ARP/ICMP | `arp-scan`, `netdiscover`, `nmap` | `pnet` |
| Portas | SYN/connect/UDP scan | `nmap`, `masscan`, `rustscan` | `pnet`, `tokio` |
| Tráfego | Captura + dissecação | `tcpdump`, `tshark`, `wireshark` | `pcap`, `etherparse` |
| MITM | ARP spoofing | `ettercap`, `bettercap` | `pnet` |
| Nomes locais | LLMNR/NBT-NS/WPAD | `responder` | `pnet` (UDP 5355/137) |
| Wi-Fi | Deauth, handshake, PMKID | `aircrack-ng`, `hcxdumptool` | `pcap` (radiotap) |
| Roteador | TR-069, SNMP, UPnP | `snmpenum`, `upnp` | `mdns-sd`, crates `snmp`/`upnp` |
| Senha fraca | Geração de wordlist por palavras-chave | `hashcat --stdout`, rules | motor próprio (puro) |
| Hash | Quebra offline (GPU/CPU) | `hashcat`, `john` | subprocesso |
| Autenticação | Força bruta online | `hydra` | `reqwest` + adapter de roteador |

## Escopo e responsabilidade

Tudo aqui serve para **teste de segurança autorizado** das redes em que você presta serviço.
Tenha autorização por escrito do dono da rede antes de escanear, capturar ou interferir em
qualquer coisa. Varredura e MITM em rede de terceiros sem autorização é crime (no Brasil,
art. 154-A do Código Penal e Lei 14.155/2021). A ferramenta deve manter um alvo explícito e
limites de taxa para não virar arma de uso indiscriminado.

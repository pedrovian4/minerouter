# 03 — MITM e ataques de rede

Interferência ativa: posicionar-se entre o alvo e o destino para ler ou alterar o tráfego.
É a ponte entre "monitorar" (02) e "extrair" (05).

## ARP spoofing / poisoning

O protocolo ARP não autentica. Quem responde primeiro vence a cache. Enviando respostas ARP
forjadas ("o gateway está no MEU MAC") para a vítima, e vice-versa, todo o tráfego dela passa
por você antes de seguir.

- **Fluxo**: mandar `ARP reply` contínuo (a cache expira em segundos) → ativar IP forwarding
  (`/proc/sys/net/ipv4/ip_forward=1`) → ler/repassar os pacotes.
- **Efeito colateral**: se parar de repassar, derruba a vítima (DoS involuntário).
- **Detecção no alvo**: par MAC↔IP duplicado, `arpwatch`, tabela ARP estática.

**Referências**: `ettercap -T -M arp:remote /gateway/ /vitima/`, `bettercap` (módulo `arp.spoof`),
`arpspoof -i eth0 -t vitima gateway`.

## DNS spoofing / poisoning

Redirecionar a resolução de nomes para onde você quer.

| Variante | Como |
| --- | --- |
| DNS spoofing via MITM | Interceptar a query UDP 53 e responder antes do servidor real |
| DNS cache poisoning | Resposta forjada com ID de transação adivinhado (mais difícil hoje) |
| DNS hijack de host | Alterar `/etc/hosts` ou o DNS do roteador (se tiver acesso) |

**Referências**: `bettercap` (`dns.spoof`), `dnsspoof`.

## DHCP: exaustão e servidor falso

- **DHCP starvation**: pedir muitos leases com MACs falsos até esgotar o pool; o servidor real
  para de responder.
- **Rogue DHCP**: responder primeiro com gateway = seu IP, levando o tráfego para você.
- **Detecção**: `dhcp snooping` no switch; por isso é comum em rede corporativa.

## Poisoning de resolução de nomes Windows

LLMNR (UDP 5355) e NBT-NS (UDP 137) respondem a consultas de nome na rede local sem
autenticação. WPAD (proxy automático) também. Responder a essas consultas entrega hashes
NetNTLM que depois são quebrados offline. É o que o `responder` faz.

**Referências**: `responder -I eth0`, `impacket-smbserver`.

## Saltos de camada 2

- **MAC flooding**: inundar o switch com MACs falsos para estourar a tabela CAM; switches
  antigos passam a repetir em todas as portas (vira hub) e permitem sniffing. Switches modernos
  com port-security neutralizam.
- **VLAN hopping**: `double tagging` (dois 802.1Q) ou `switch spoofing` (DTP) para alcançar
  outra VLAN. Alvo de rede corporativa segmentada, não de residencial.

## Session hijacking

Roubar uma sessão já autenticada em vez de descobrir a senha:

- **Cookie de sessão**: via sniffing em HTTP puro (02) ou XSS no cliente.
- **TCP hijacking**: prever número de sequência e injetar pacotes — raro hoje com TCP
  aleatorizado e TLS.
- **Sidejacking**: capturar cookie em Wi-Fi aberto e reutilizar (o motivo de "rede aberta" ser
  perigosa).

## Como isso entra no minerouter

O núcleo é **injetar e repassar pacotes crus**: o crate `pnet` monta frames Ethernet/ARP/IP.
A TUI ganha uma ação "MITM (ARP)" que liga o spoofing e o forwarding, com aviso e confirmação;
o MCP expõe `arp_spoof_start/stop(target)`, `dns_spoof(table)`. Guardrails obrigatórios:
registrar o alvo, limitar a um host por vez e restaurar a tabela ARP ao encerrar (enviar as
respostas ARP verdadeiras), para não derrubar a rede do cliente ao sair.

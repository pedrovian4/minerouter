# 06 — Roteadores e protocolos de acesso

O `minerouter` hoje fala com **um** Huawei via HTTP + login por formulário. Para "acessar
outros roteadores", é preciso entender os outros protocolos de gestão e descoberta que eles
expõem — muitos mais perigosos que o painel web, porque são o vetor de invasão real.

## Como um roteador é gerenciado

| Interface | Porta | Risco típico | Nota |
| --- | --- | --- | --- |
| HTTP(S) painel | 80/443 | Senha padrão, sem TLS, CSRF | É o que o `client.rs` já faz |
| Telnet | 23 | Senha padrão, tudo em claro | Comum em roteadores antigos |
| SSH | 22 | Chave fraca, senha padrão | Melhor quando existe |
| SNMP | 161 | Community string `public`/`private` | Leitura E escrita às vezes |
| TR-069 (CWMP) | 7547 | ACS exposto, sem auth | Vetor grave, padrão das operadoras |
| UPnP | 1900/5000 | Ações sem auth | Expõe port mapping e info do device |

## TR-069 / CWMP

Protocolo de autoprovisionamento: a operadora configura o roteador remotamente via um ACS
(Auto Configuration Server) em SOAP/HTTP. Por que importa:

- Porta **7547** exposta na WAN em muitos CPEs.
- Acesso indevido permite ler a senha do Wi-Fi, reconfigurar DNS, abrir portas.
- É o vetor de ataques em massa a roteadores (ex.: Mirai mirava outros, mas o CWMP é usado em
  campanhas de sequestro de roteador).
- No teste: checar se a porta 7547 responde e se o ACS aceita conexão não autorizada.

**Referências**: `nmap -p 7547 --script cwmp`, busca por `InternetGatewayDevice` no SOAP.

## SNMP

Protocolo de monitoramento (e, com community de escrita, de configuração).

- **v1/v2c**: autentica por "community string" em claro. Padrões: `public` (leitura) e
  `private` (escrita).
- **OIDs** de interesse: `1.3.6.1.2.1.1.1.0` (sysDescr), `1.3.6.1.2.1.2.2.1.10/16`
  (octetos por interface = tráfego), `1.3.6.1.2.1.1.3.0` (uptime).
- **v3**: autenticação e criptografia reais (USM). Pouco usado em CPE doméstico.
- Community de escrita permite derrubar interface, mudar rota, reiniciar.

**Referências**: `snmpwalk -v2c -c public <ip>`, `snmpset`, `nmap --script snmp-info`.

## UPnP (SSDP + SOAP)

Descoberta e controle de dispositivos na LAN, sem autenticação nenhuma.

- **SSDP** (UDP 1900): anuncia dispositivos e serviços; dá modelo, fabricante, versão.
- **SOAP** (HTTP na porta do device): ações como `AddPortMapping` (abrir porta no NAT),
  `GetExternalIPAddress`, `GetStatusInfo`.
- Risco: qualquer processo da LAN pode abrir portas no roteador (era o vetor do "UPnP hack").
- No teste: enumerar via SSDP, depois interrogar as ações SOAP para provar falta de auth.

**Referências**: `upnp-inspector`, `nmap --script broadcast-upnp-info`, `miranda-upnp`.

## mDNS / DNS-SD

Descoberta de serviços (`_http._tcp`, `_printer._tcp`, `_airplay._tcp`) via multicast 5353.
Passivo e útil para achar o que tem na rede (TVs, impressoras, roteadores) sem tocar em nada.
É o que o Avahi/Bonjour fazem.

## Credenciais padrão e firmware

- Bases de senha padrão por modelo (roteadores chineses baratos são o alvo clássico).
- **Firmware**: baixar o `.bin` e analisar com `binwalk` acha backdoors, chaves embutidas e
  credenciais hardcoded. É teste ofensivo de produto, não de rede.
- O painel Huawei do `minerouter` já usa um token anti-CSRF e senha em Base64: prova que o
  fabricante tentou; o ponto fraco é o **HTTP sem TLS** (senha trafega legível na LAN, como o
  README já admite).

## Como isso entra no minerouter

O ponto-chave da arquitetura (ver 07): **não dá para escrever um `client.rs` por fabricante**.
Em vez disso, um *adapter* por protocolo de acesso:

- `http` (já existe, Huawei) — generalizar o fluxo login + fetch.
- `snmp` — leitura (monitoramento) e escrita (config).
- `upnp` — descoberta SSDP + ações SOAP.
- `tr069` — probe e interação SOAP com ACS.
- `ssh`/`telnet` — execução de comandos de diagnóstico (`ifconfig`, `arp`, `iptables`).

Cada adapter expõe uma interface comum (`list_devices`, `traffic`, `status`), e a TUI/MCP
passam a operar sobre essa interface, não sobre um fabricante específico.

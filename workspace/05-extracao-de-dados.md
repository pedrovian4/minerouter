# 05 — Extração de dados

O objetivo final do teste: provar que dado sensível vaza. Seja em claro na rede, seja obtido
por acesso a serviço mal configurado.

## Colheita de credenciais em claro

Serviços legados trafegam segredo sem criptografia. Capturá-los (02) já é a extração.

| Protocolo | O que vaza | Como |
| --- | --- | --- |
| HTTP Basic/Digest | usuário:senha | Cabeçalho `Authorization` |
| FTP | usuário:senha | Comandos `USER`/`PASS` |
| Telnet | usuário:senha, tecla a tecla | Stream em claro |
| SNMP v1/v2c | community string (a "senha") | Pacote em claro |
| SMTP/POP3/IMAP | credenciais | Autenticação legada em claro |
| SMB v1 | hash NetNTLM | Resposta a desafio |

**Referências**: `ettercap`/`bettercap` com `net.sniff`, `dsniff`, `responder` (para hashes).

## Hashes e quebra offline

MITM de resolução de nomes (03) entrega hashes NetNTLM. Handshake WPA2 (04) entrega hash de
senha. A quebra é offline, com dicionário:

- **hashcat** / **john**: `hashcat -m 5600` (NetNTLMv2), `-m 22000` (WPA2), `-m 1000` (NTLM).
- Wordlists: `rockyou.txt`, `SecLists`, ou geradas por regras (`--rule`).
- Ataque híbrido e máscara quando o padrão da senha é conhecido (ex.: `SenhaAno!`).

## Enumeração de compartilhamentos

- **SMB**: listar compartilhamentos e arquivos acessíveis sem senha ou com conta fraca.
  `smbclient -L //alvo -N`, `enum4linux`, `crackmapexec smb`.
- **NFS**: exportações acessíveis (`showmount -e alvo`).
- **HTTP**: diretórios e arquivos expostos, `feroxbuster`/`gobuster`, `curl -I` nos painéis.
- **UPnP/SSDP**: dispositivos que expõem descrições e ações (ver 06).

## Análise de PCAP

Depois da captura, tirar o conteúdo útil:

| Tarefa | Como |
| --- | --- |
| Extrair arquivos de HTTP | `tshark --export-objects http,dir captura.pcap` |
| Seguir stream TCP | Wireshark "Follow TCP stream" / `tshark -z follow` |
| Filtrar credenciais | `dsniff`, `ngrep`, `tshark -Y "http.request.method==POST"` |
| Carving de imagens/arquivos | `foremost`, `binwalk` |

Em Rust, dá para reimplementar o essencial: remontar streams TCP e reconstruir o corpo HTTP.

## Exfiltração e canais escondidos

Pensar como o atacante que já está dentro e quer tirar dados sem ser notado:

- **DNS tunneling**: dados em subdomínios de consultas DNS (porta 53 quase sempre aberta).
  `iodine`, `dnscat2`.
- **HTTP/HTTPS beaconing**: envio periódico pequeno para um C2.
- **ICMP tunneling**: dados dentro do payload do ping.
- **Sinal de tráfego**: volume anormal de upload é a pista (liga com o "top talkers" de 02).

Para o teste de segurança, isso vira: conseguir exfiltrar um arquivo-canário por DNS e provar
que o monitoramento não detectou. Documenta a falha de detecção, não só a falha de entrada.

## Como isso entra no minerouter

- TUI: aba "Extração" com (a) credenciais capturadas em claro ao vivo, (b) objetos extraídos de
  uma captura, (c) resultado de enumeração de compartilhamento.
- MCP: `harvest_credentials(iface, seconds)`, `extract_http_objects(pcap)`, `enum_smb(host)`.
- Rust: remontagem de stream TCP (seguir números de sequência), parse de HTTP/DNS/FTP, e
  integração com `hashcat`/`john` como subprocesso (mesmo padrão do `ping` em `net.rs`).
- Tudo que for captura, hash e saída de quebra vai para a pasta ignorada; nunca para o repo.

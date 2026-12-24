# minerouter

![A TUI em uso: menu, lista de aparelhos, busca, ping, bloqueio, conexão e Wi-Fi](docs/tui.gif)

Gerencie e teste a rede pelo terminal, sem abrir o painel web.

A ideia é atender vários roteadores. Por enquanto só há um:

| Roteador | Situação |
| --- | --- |
| Huawei EG8145X6-10 (firmware V5R023) | funciona |
| Outros Huawei com a mesma interface | podem funcionar, não testados |

## Instalação

Precisa do [Rust](https://rustup.rs) 1.89 ou mais novo, em Linux ou macOS.

```bash
cargo install --git ssh://git@github.com/pedrovian4/minerouter minerouter
minerouter
```

A instalação cria também o `mr`, um atalho para o mesmo programa: `mr`, `mr mcp`, `mr remote` e
`mr setup`.

Para rodar a partir do código: `cargo run`.

## Configuração

Para capturar tráfego (`top_talkers`) sem precisar de root toda vez, conceda a capability ao
tcpdump uma única vez (o sudo pede a sua senha):

```bash
minerouter setup
```

Isso roda `sudo setcap cap_net_raw,cap_net_admin+eip $(which tcpdump)`.

## Tela inicial

A TUI abre num menu de ferramentas: Roteador (admin), Descoberta, Tráfego e Ofensivo.

| Tecla | Ação |
| --- | --- |
| `↑` `↓` | escolher a ferramenta |
| `Enter` | abrir |
| `1`..`4` | abrir direto |
| `q` | sair |

## O que dá para fazer

- **Dispositivos**: quem está na rede, com sinal, velocidade, tempo de conexão e **fabricante
  pelo MAC** (Apple, Xiaomi, TP-Link...). Permite testar ping e bloquear por MAC.
- **Descoberta**: quem está na sub-rede local (tabela ARP + ping sweep), com IP, MAC e
  fabricante.
- **Tráfego**: captura pacotes e mostra os maiores emissores por MAC (top talkers).
- **Ofensivo**: os alvos da rede para teste de segurança. Ações (ARP spoof, deauth) saem pelo
  MCP e exigem root.
- **Conexão**: sinal da fibra, estado das WANs, CPU, memória e tempo ligado.
- **Wi-Fi**: redes e rádios de 2,4 e 5 GHz, com liga e desliga.

| Tecla | Ação |
| --- | --- |
| `1` `2` `3` | trocar de aba |
| `/` | filtrar dispositivos |
| `p` | ping no aparelho selecionado |
| `b` | bloquear ou liberar |
| `w` | ligar ou desligar o rádio (aba Wi-Fi) |
| `←` `→` | rolar as colunas em telas estreitas |
| `r` | atualizar |
| `Esc` | voltar ao menu |
| `Ctrl+R` | reiniciar o roteador |
| `q` | sair |

Bloquear, mexer no rádio e reiniciar pedem confirmação.

## Acesso pelo celular

`minerouter remote` serve o MCP por HTTP, para usar pelo celular (veja o app
[minerouter-app](https://github.com/pedrovian4/minerouter-app)).

```bash
minerouter remote
```

Detecta o IP da rede sozinho e imprime um **QR code** com a conexão (URL + token): escaneie
com o app para configurar sem digitar nada. Se quiser outro endereço, use `--bind` e `--qr-url`.

Autentica por `Authorization: Bearer <token>`. O token vem de `--token`, da env
`MINEROUTER_TOKEN`, ou é gerado e impresso.

O transporte criptografado fica por conta de um túnel (Tailscale/WireGuard). Não exponha a
porta na internet: o servidor deve ficar dentro do túnel.

## MCP

![Um assistente usa as ferramentas do minerouter para achar o problema da TV e bloquear um aparelho](docs/mcp.gif)

`minerouter mcp` inicia um servidor MCP por stdio, que usa o login salvo pela TUI. Entre
uma vez pela TUI antes de usar. No Claude Code:

```bash
claude mcp add --scope user minerouter -- minerouter mcp
```

| Ferramenta | Tipo |
| --- | --- |
| `list_devices`, `connection_status`, `wifi_status`, `ping_device` | leitura |
| `discover_hosts`, `scan_ports`, `banner` | descoberta (leitura) |
| `discover_services` | mDNS/SSDP (nome que cada dispositivo se anuncia) |
| `routing_table`, `scan_network` | rotas e varredura de sub-redes (desvio de rota) |
| `snmp_get`, `snmp_walk` | roteadores por SNMP (leitura) |
| `top_talkers` | tráfego (leitura, exige root) |
| `identify_device`, `security_suggestions` | IA (DeepSeek) para identificar e sugerir testes |
| `generate_wordlist`, `crack_hash` | leitura (offline) |
| `block_device`, `unblock_device`, `set_wifi_radio`, `reboot_router` | altera o roteador |
| `brute_force_login` | testa senha ao vivo (ssh/telnet/ftp) |
| `arp_spoof` | MITM por ARP spoof (exige root) |
| `list_aps`, `deauth` | Wi-Fi ofensivo (exige modo monitor) |

- `discover_hosts` lista os hosts da rede local (ARP + ping) com fabricante; `scan_ports`
  varre portas abertas (TCP connect); `banner` lê o banner de um serviço.
- `snmp_get`/`snmp_walk` falam com qualquer roteador que exponha SNMP v1/v2c (community
  string `public`/`private`), para monitorar tráfego (IF-MIB) e ler modelo/firmware.
- `top_talkers` captura pacotes com o tcpdump e lista os maiores emissores por MAC.
- `discover_services` acha o nome que cada dispositivo se anuncia por mDNS/SSDP (ex.:
  `tasmota-cozinha`, `esphome-sala`), a pista mais forte para identificar IoT.
- `routing_table` lista as rotas do sistema; `scan_network` varre sub-redes por CIDR. Juntos
  revelam a rede privada alcançável a partir de uma rede pública/guest (desvio de isolamento
  por rota), cenário comum em IoT.
- `identify_device` e `security_suggestions` usam um LLM (DeepSeek) para dizer o que um
  dispositivo provavelmente é e sugerir próximos testes. Exigem `DEEPSEEK_API_KEY` no ambiente.
- `generate_wordlist` gera candidatos de senha a partir de palavras-chave (nome do mercado,
  cidade...), para provar senha fraca.
- `crack_hash` quebra hash offline com o hashcat; `brute_force_login` testa ao vivo com o hydra.
  Ambos precisam dos binários instalados.

No MCP a confirmação fica por conta do cliente. Não libere as ferramentas de escrita para
rodar sem perguntar.

## Login

Com "Lembrar neste computador" marcado (o padrão), endereço e usuário vão para
`~/.config/minerouter/config.json` e a senha para o chaveiro do sistema. O painel do
roteador só fala HTTP, então a senha trafega sem criptografia na rede local. Use numa
rede em que você confia.

O roteador bloqueia o acesso depois de 3 senhas erradas. A TUI nunca repete um login
recusado.

## Limitação

Aparelhos atrás de um repetidor aparecem na porta LAN dele. O sinal Wi-Fi desses
aparelhos só existe no painel do repetidor.

## Testes

```bash
cargo test
```

## Refazer os GIFs

As telas são da TUI real com aparelhos fictícios. A conversa do GIF do MCP é ilustrativa.
Precisa de Chrome, ffmpeg e internet (as fontes vêm do Google Fonts).

```bash
cargo run -p motion -- capture
cargo run -p motion -- gif tui
cargo run -p motion -- gif mcp
```

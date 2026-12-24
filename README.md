# ont-tui

![A TUI em uso: login, lista de aparelhos, busca, ping, bloqueio, conexão e Wi-Fi](docs/tui.gif)

Gerencie o roteador pelo terminal, sem abrir o painel web. Feito para o Huawei
EG8145X6-10 (firmware V5R023). Outros modelos Huawei com a mesma interface podem
funcionar, mas não foram testados.

## Instalação

```bash
uv tool install git+ssh://git@github.com/pedrovian4/ont-tui
ont-tui
```

Para rodar a partir do código: `uv run ont-tui`.

## O que dá para fazer

- **Dispositivos**: quem está na rede, com sinal, velocidade e tempo de conexão. Permite testar ping e bloquear por MAC.
- **Conexão**: sinal da fibra, estado das WANs, CPU, memória e tempo ligado.
- **Wi-Fi**: redes e rádios de 2,4 e 5 GHz, com liga e desliga.

| Tecla | Ação |
| --- | --- |
| `1` `2` `3` | trocar de aba |
| `/` | filtrar dispositivos |
| `p` | ping no aparelho selecionado |
| `b` | bloquear ou liberar |
| `w` | ligar ou desligar o rádio (aba Wi-Fi) |
| `r` | atualizar |
| `Ctrl+R` | reiniciar o roteador |
| `q` | sair |

Bloquear, mexer no rádio e reiniciar pedem confirmação.

## MCP

![Um assistente usa as ferramentas do ont-tui para achar o problema da TV e bloquear um aparelho](docs/mcp.gif)

`ont-tui mcp` inicia um servidor MCP por stdio, que usa o login salvo pela TUI. Entre uma
vez pela TUI antes de usar. No Claude Code:

```bash
claude mcp add --scope user ont-tui -- ont-tui mcp
```

| Ferramenta | Tipo |
| --- | --- |
| `list_devices`, `connection_status`, `wifi_status`, `ping_device` | leitura |
| `block_device`, `unblock_device`, `set_wifi_radio`, `reboot_router` | altera o roteador |

No MCP a confirmação fica por conta do cliente. Não libere as ferramentas de escrita para
rodar sem perguntar.

## Login

Com "Lembrar neste computador" marcado (o padrão), endereço e usuário vão para
`~/.config/ont-tui/config.json` e a senha para o chaveiro do sistema. O painel do
roteador só fala HTTP, então a senha trafega sem criptografia na rede local. Use numa
rede em que você confia.

O roteador bloqueia o acesso depois de 3 senhas erradas. A TUI nunca repete um login
recusado.

## Limitação

Aparelhos atrás de um repetidor aparecem na porta LAN dele. O sinal Wi-Fi desses
aparelhos só existe no painel do repetidor.

## Testes

```bash
uv run pytest
```

## Refazer os GIFs

As telas são da TUI real com aparelhos fictícios. A conversa do GIF do MCP é ilustrativa.
Precisa de Chrome, ffmpeg e internet (as fontes vêm do Google Fonts).

```bash
uv run python docs/motion/capture.py
uv run --with playwright python docs/motion/render.py tui
uv run --with playwright python docs/motion/render.py mcp
```

# ont-tui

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

# 10 — Acesso remoto (celular)

Usar o minerouter pelo celular, com o computador do consultor como servidor, sem abrir a
ferramenta para a internet de forma insegura.

## O problema

O MCP hoje é por **stdio** (local, no próprio terminal). O celular não alcança. Para usar de
fora, precisa de um transporte de rede seguro. E esta ferramenta é sensível: consegue
reiniciar roteador, fazer MITM e força bruta. Mal protegida, exposta, vira acesso de terceiro
à rede do cliente.

## Modelo de ameaça

- Capacidade destrutiva: reiniciar, derrubar, alterar roteador e rede.
- Alvo de varredura na internet: porta aberta é descoberta em minutos.
- Se o acesso vazar, o atacante opera como se fosse o consultor.

Então: **transporte criptografado + autenticação forte + menor privilégio**.

## Duas formas de proteger o transporte

| Abordagem | Como | Prós | Contras |
| --- | --- | --- | --- |
| Túnel (Tailscale/WireGuard) | Celular e computador formam rede privada; o MCP roda só dentro dela | Segurança delegada ao túnel (chaves WireGuard), nada exposto, quase zero código de segurança | Celular precisa do app do túnel |
| HTTPS próprio + token | Servidor TLS no computador (Let's Encrypt ou autoassinado + pinning) com token bearer | Independe de terceiros | Cert + renovação + cuidado com porta aberta |

**Recomendação: túnel + token**, em profundidade. O túnel resolve transporte e identidade do
dispositivo; o token limita o que uma sessão faz e permite revogar.

## Arquitetura

```
Celular (app/PWA) ──WireGuard/túnel──▶ Computador (minerouter remote) ──▶ ferramentas locais
                                          MCP over HTTP (127.0.0.1/interface do túnel)
```

1. `minerouter remote` sobe um servidor MCP over HTTP (streamable/SSE), escutando só na
   interface do túnel (`100.x.x.x` do Tailscale) ou em `127.0.0.1` atrás de um proxy local.
2. Autentica por **bearer token** no cabeçalho `Authorization`, gerado uma vez
   (`minerouter remote --token`) e revogável.
3. O celular roda um cliente MCP que fala HTTP: um **PWA** (instalável) ou app nativo.
4. As anotações `destructive_hint` já existentes no MCP continuam valendo: o cliente pede
   confirmação para ação perigosa, e o token pode carregar um **escopo** (ex.: só leitura).

## O "app de comunicação"

- **PWA** é o caminho mais curto: uma página web servida pelo próprio computador sobre HTTPS,
  instalável na tela inicial, falando MCP over HTTP/SSE. Sem loja de apps, atualização
  automática, funciona em Android e iPhone.
- **Nativo** (Flutter/React Native) só se precisar de recurso do aparelho (notificações,
  biometria, NFC).

## Guardrails específicos

1. Nada de porta aberta na internet: só dentro do túnel.
2. Token com expiração/revogação; nunca em log nem no repositório (`.gitignore` já cobre).
3. Escopo por token: o celular pode ficar restrito a leitura/monitoramento; ação destrutiva
   exige token de maior privilégio ou confirmação explícita.
4. Auditoria: registrar cada chamada remota (quem, qual ferramenta, quando).

## Verificar antes de codificar

- Se o `rmcp` suporta transporte HTTP/SSE (streamable). Se não, um adapter fino HTTP→stdio
  resolve: o `remote` recebe HTTP e fala com o servidor MCP stdio que já existe.
- Tailscale/WireGuard é camada externa recomendada, não código do minerouter.

## Fase

Vira **Fase 7** no plano: subcomando `remote` + transporte MCP HTTP + autenticação por token,
com o túnel como camada externa recomendada.

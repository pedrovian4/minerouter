# 09 — Ataques de senha e força bruta

Provar que uma senha é fraca é o teste que mais gera ação no cliente. O consultor não precisa
"invadir": precisa **demonstrar**, com a senha real na tela, que a proteção era previsível. Este
domínio cobre quebra offline, força bruta online e a geração de candidatos a partir de
palavras-chave do contexto do cliente (nome do mercado, cidade, ano).

## As três ferramentas de referência

| Ferramenta | Tipo | Uso | Prerequisito |
| --- | --- | --- | --- |
| Hashcat | Offline | Quebrar hash com GPU (WPA2, NTLM, MD5, SHA, etc.) | Ter o hash; GPU ajuda muito |
| John the Ripper | Offline | Quebrar hash, versátil, bom em CPU | Ter o hash |
| Hydra | Online | Força bruta contra serviço vivo (SSH, FTP, HTTP, Telnet, SMB) | Rede + alvo acessível |

- **Offline** = você já tem o hash (capturado em 04/05) e quebra sem tocar no alvo. Ilimitado
  em tentativas, mas o custo cresce com a complexidade da senha.
- **Online** = tenta senha por senha contra o serviço real. Limitado por taxa, lockout e log.

## Quebra offline (hashcat / john)

O ataque não quebra o algoritmo; adivinha a senha e compara o hash.

| Hash comum | `hashcat -m` | De onde vem |
| --- | --- | --- |
| MD5 | 0 | Bancos de dados vazados |
| NTLM | 1000 | Windows |
| NetNTLMv2 | 5600 | Responder (03) |
| SHA-256 (Unix) | 1400 | `/etc/shadow` |
| WPA/WPA2 (PMKID/handshake) | 22000 | Captura Wi-Fi (04) |
| bcrypt | 3200 | Sistemas modernos |

Modos que importam:

- **Dicionário**: `hashcat -m 22000 captura.hc22000 wordlist.txt`.
- **Regras**: transformar cada palavra (`-r rules/best64.rule`) — maiúsculas, leet, sufixos.
- **Máscara**: quando se conhece o padrão (`?u?l?l?l?l?d?d!` = `Senha99!`).
- **Híbrido**: dicionário + máscara (`-a 6 wordlist ?d?d`).

**Referências**: `hashcat -m 0 -a 0 hash.txt rockyou.txt`, `john --wordlist=rockyou.txt hash.txt`,
`john --format=Raw-MD5 --rules=Single hash.txt`.

## Força bruta online (hydra)

Contra o serviço vivo. O que dá para testar:

| Alvo | Exemplo hydra |
| --- | --- |
| SSH | `hydra -l admin -P lista.txt ssh://192.168.0.1` |
| Telnet | `hydra -l admin -P lista.txt telnet://192.168.0.1` |
| Painel HTTP (form) | `hydra -l admin -P lista.txt http-post-form://alvo/login.cgi:User=^USER^&Pass=^PASS^:F=erro` |
| FTP | `hydra -l admin -P lista.txt ftp://192.168.0.1` |
| SMB | `hydra -l admin -P lista.txt smb://192.168.0.1` |

O painel do Huawei do `minerouter` é um alvo perfeito: login por POST em `/login.cgi`. O
próprio `client.rs` já sabe montar o formulário; a força bruta é só iterar a wordlist com o
mesmo fluxo.

**Cuidado com lockout**: o Huawei bloqueia após 3 senhas erradas. Uma força bruta ingênua
derrubaria o painel do cliente. Por isso o módulo precisa de **limite de taxa, pausa e
detecção de lockout** (parar e avisar quando o alvo parar de responder ou devolver o erro de
bloqueio).

## Gerando candidatos plausíveis (o caso do supermercado)

A senha fraca raramente é aleatória; é o **nome do estabelecimento + um número**. A geração a
partir de palavras-chave é o que faz o teste funcionar sem dicionário gigante.

Entrada: palavras-chave fornecidas pelo consultor.

```
palavras: ["supermercado", "saojoao", "sao joao", "mercadinho"]
anos:     [2020..=2025]
```

Transformações aplicadas sobre cada palavra:

| Tipo | Exemplo (palavra `saojoao`) |
| --- | --- |
| Capitalização | `Saojoao`, `SAOJOAO`, `SaoJoao` |
| Leet | `s4oj040`, `s@0j0@0` |
| Sufixos numéricos | `saojoao1`, `saojoao123`, `saojoao2024` |
| Prefixos numéricos | `123saojoao` |
| Símbolos | `saojoao!`, `saojoao@`, `saojoao#` |
| Combinações | `Saojoao@2024`, `saojoao123!` |
| Junção de duas palavras | `supermercadossaojoao` |

Isso é um **motor de mutação determinístico**: entrada + regras = lista ordenada de candidatos,
priorizando os padrões humanos (sufixo de ano, `123`, `!`). Sem rede, sem efeito colateral —
perfeito para expor como ferramenta MCP pura.

## Como isso entra no minerouter

Três ferramentas MCP + uma tela na TUI, todas com a mesma lógica compartilhada (`password.rs`):

| MCP | O que faz | Offline? |
| --- | --- | --- |
| `generate_wordlist` | Palavras-chave + regras → lista de candidatos | Sim, puro |
| `crack_hash` | Quebra um hash via hashcat/john (subprocesso) | Sim |
| `brute_force_login` | Testa candidatos contra um serviço (SSH/HTTP/Telnet) | Não |

- `generate_wordlist` é o coração do caso do supermercado: o consultor fornece o nome do
  mercado pelo MCP, recebe a lista plausível e usa `brute_force_login` contra o painel do
  roteador para **mostrar a senha na tela** como evidência.
- `crack_hash` usa o mesmo padrão do `ping` em `net.rs`: subprocesso com `env_clear` e
  timeout, nunca shell solto.
- Guardrails de `brute_force_login`: alvo autorizado, limite de tentativas, atraso entre
  tentativas, e parada imediata ao detectar lockout (para não derrubar o painel do cliente).
- A wordlist gerada é evidência e vai para a pasta ignorada (`.gitignore` já cobre `wordlists/`).

## Ordem das fases

A geração de wordlist (`generate_wordlist`) é pura e entra cedo. A força bruta online depende
da abstração de roteador (Fase 2) para saber como o alvo autentica. Por isso este domínio vira
**Fase 6**, depois das demais, mas `generate_wordlist` pode ser adiantado por ser isolado.

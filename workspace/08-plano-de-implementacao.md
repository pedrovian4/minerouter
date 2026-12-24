# 08 — Plano de implementação

Como transformar o levantamento (01–07) em código, em fases revisáveis, cada uma num worktree.

## O problema do fluxo atual

A TUI abre direto no login do admin (`App::new` já cria `login: Some(LoginForm)`). Isso
funciona para uma ferramenta de um único roteador, mas não escala: descoberta, monitoramento e
teste ofensivo **não exigem** login de roteador, e vários deles acontecem sobre a rede, não
sobre um aparelho autenticado.

## Novo fluxo da TUI

A TUI ganha uma **tela inicial (Home)** que abre antes de tudo. É um menu de ferramentas.

```
┌──────────────────────────────────────────────────┐
│  minerouter                                       │
│  rede local: 192.168.18.0/24  (gateway detectado) │
│                                                   │
│  ▸ 1  Roteador      gerenciar o admin             │
│    2  Descoberta    quem e o quê está na rede     │
│    3  Tráfego       vazão e captura de pacotes    │
│    4  Ofensivo      varredura, MITM, Wi-Fi        │
│                                                   │
│  ↑↓ seleciona   Enter abre   1..4 direto   q sai  │
└──────────────────────────────────────────────────┘
```

Máquina de estados:

```
Home ──Enter/1──▶ Roteador ──(sem sessão)──▶ Login ──ok──▶ Tabs (Dispositivos/Conexão/Wi-Fi)
  ▲                                                    │
  └────────────── Esc ─────────────────────────────────┘
  │
  ├──Enter/2──▶ Descoberta ──▶ sub-telas (Hosts / Portas / Serviços)
  ├──Enter/3──▶ Tráfego    ──▶ sub-telas (Vazão / Captura / Fluxos)
  └──Enter/4──▶ Ofensivo   ──▶ sub-telas (Varredura / MITM / Wi-Fi)
```

Regras:

- `q` sai de qualquer lugar (global), `Esc` volta da ferramenta para a Home (sessão de
  roteador continua viva no Runner; reentrar em Roteador volta às tabs sem novo login).
- Roteador é a única ferramenta que exige login; as outras agem sobre o alvo/rede direto.
- Confirmação continua obrigatória para toda escrita (bloquear, reiniciar, spoof, deauth).

## Estado no `App`

```rust
pub enum Screen { Home, Router, Discover, Traffic, Offensive }

pub struct App {
    pub screen: Screen,        // onde estamos
    pub home_selected: usize,  // item do menu
    pub login: Option<LoginForm>,  // Some = mostrando login do Roteador
    saved: Login,              // pré-preenche o login quando precisar
    pub tab: Tab,              // tabs dentro de Roteador (atual)
    // ... dados atuais do roteador
    // ... dados novos por tela (hosts, portas, fluxos, APs)
}
```

O `key()` passa a despachar por `screen` (depois dos atalhos globais e do confirm):
`Home -> home_key`, `Router -> main_key` (o atual), e as novas telas ganham seus handlers.

## Módulos novos

```
src/
  screen.rs      enum Screen + metadados do menu (ou fica em app.rs)
  discover.rs    ARP table, ping sweep, mDNS/SSDP, port scan, banner   (01)
  capture.rs     libpcap + dissecação (etherparse)                     (02, 05)
  mitm.rs        ARP/DNS spoofing (pnet)                               (03)
  wireless.rs    monitor mode, deauth, handshake/PMKID                 (04)
  harvest.rs     credenciais em claro, enumeração, PCAP                (05)
  router/        trait Router + adapters (http, snmp, upnp, ssh)       (06)
  password.rs    geração de wordlist, quebra offline, força bruta      (09)
```

`net.rs` vira o ponto comum de E/S de baixo nível (além de `ping`, helpers de pacote cru,
leitura de `/proc/net/arp`, e subprocessos no padrão do ping).

## Fases (uma por worktree)

Cada fase termina com `cargo test` verde e é mesclada antes da próxima. A ordem é por risco:
passivo e reversível primeiro; o que interfere na rede do cliente, por último.

| Fase | Worktree | Conteúdo | Risco |
| --- | --- | --- | --- |
| 0 | `fase-0-home` | Tela Home + `Screen` + navegação; Roteador atrás dela | nenhum |
| 1 | `fase-1-descoberta` | `discover.rs`: ARP, ping sweep, mDNS/SSDP; tela + MCP | passivo |
| 2 | `fase-2-roteadores` | trait `Router` + `HttpRouter` (refatorar `client.rs`) + `SnmpRouter` | nenhum (refactor) |
| 3 | `fase-3-trafego` | `capture.rs`: captura + dissecação + top talkers; tela + MCP | passivo |
| 4 | `fase-4-ofensivo` | port scan + `mitm.rs` (ARP/DNS spoof, com restauração) | ativo |
| 5 | `fase-5-wireless` | `wireless.rs`: monitor mode, deauth, handshake/PMKID | ativo |
| 6 | `fase-6-senhas` | `password.rs`: `generate_wordlist` (puro), `crack_hash` (offline), `brute_force_login` (online, com proteção de lockout) | ativo |
| 7 | `fase-7-remoto` | subcomando `remote`: MCP over HTTP + autenticação por token; túnel (Tailscale/WireGuard) como camada externa | infra |
| 8 | `fase-8-identificacao` | `oui.rs`: fabricante pelo MAC (crate `mac_oui`) + coluna na TUI + campo no MCP | nenhum |

## Ferramentas MCP por fase

| Fase | Ferramentas |
| --- | --- |
| 0 | (sem mudança de ferramentas) |
| 1 | `discover_hosts`, `scan_ports`, `banner` |
| 2 | `list_devices`/`connection_status` generalizados, `snmp_get` |
| 3 | `capture_packets`, `traffic_stats` |
| 4 | `arp_spoof_start/stop`, `dns_spoof` |
| 5 | `list_aps`, `deauth`, `capture_handshake` |
| 6 | `generate_wordlist`, `crack_hash`, `brute_force_login` |

## Guardrails (valem em todas as fases)

1. Alvo explícito e autorizado; escopo registrado.
2. MITM/spoof restaura o estado real ao sair.
3. Limite de taxa em scan; contagem máxima em deauth.
4. Privilégio declarado (root para captura/pacote cru/monitor).
5. Capturas, hashes e dumps só na pasta ignorada (`.gitignore` já cobre).
6. Força bruta online com taxa, pausa e **detecção de lockout** (o Huawei bloqueia após 3
   erros): parar e avisar antes de derrubar o painel do cliente.

## Convenções a manter

- `app.rs` puro (efeitos sem E/S) vs `runner.rs` (tokio) — como hoje.
- Confirmação antes de escrever; nunca repetir escrita (padrão do `client.rs`).
- Testes de TUI por `snapshot`, integração com `FakeRouter`, MCP por `duplex` — estender,
  não substituir.
- **Paridade TUI/MCP**: toda capacidade que aparece na TUI também vira ferramenta MCP. A
  lógica fica num módulo compartilhado (ex.: `discover.rs`), chamado tanto pelo `runner`
  quanto pelo `mcp`. Navegação de tela é a única exceção: não tem equivalente no MCP.

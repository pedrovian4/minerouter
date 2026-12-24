# 07 — Arquitetura da solução

Como os domínios de 01–06 viram código no `minerouter`, mantendo a forma atual (TUI em
ratatui + MCP em `rmcp`, Rust, `tokio`).

## O que existe hoje

```
src/
  client.rs   Router (HTTP Huawei): login, devices, status, wifi, block, reboot
  net.rs      default_gateway() + ping()          (leitura de /proc, subprocesso)
  settings.rs Login + Store (config.json + keyring)
  app.rs      estado da TUI (efeitos puros, sem E/S)
  runner.rs   laço: executa Effect, devolve Msg    (tokio)
  ui.rs       desenho (ratatui)
  mcp.rs      servidor MCP stdio (rmcp)
  jsdata.rs   parser do JS do firmware
```

Padrões fortes que já existem e devem ser mantidos: separação estado/E-S (`app.rs` vs
`runner.rs`), login sob demanda compartilhado (`Connection` no `mcp.rs`), confirmação antes de
escrever, e "nunca repetir uma escrita".

## O problema de crescer

Tudo hoje é sobre **um roteador autenticado**. As novas capacidades (descobrir a rede,
monitorar, atacar) não são "mais um método no `Router`":

- Varredura/MITM agem sobre a **rede**, não sobre um roteador.
- Outros roteadores falam **protocolos diferentes** (HTTP, SNMP, UPnP, SSH, TR-069).
- Captura de pacote e Wi-Fi precisam de **privilégio e hardware**, que nem sempre existem.

Então a arquitetura separa três camadas: **alvo**, **acesso** e **ação**.

## Camada 1 — Alvo e escopo

Um tipo `Target` explicita sobre o quê a ferramenta opera. Tudo passa por ele, o que força a
autorização a ser registrada.

```rust
pub enum Target {
    /// A rede local inteira (descobrir, monitorar).
    Network { cidr: Ipv4Net },
    /// Um roteador/device específico.
    Host { ip: Ipv4Addr, mac: Option<String> },
}
```

Guarda a lista de alvos autorizados num arquivo de escopo (ignorado pelo `.gitignore`). A TUI
e o MCP só executam ação contra alvo autorizado, e toda escrita pede confirmação (como já
acontece com `block`/`reboot`).

## Camada 2 — Acesso (adaptadores)

Trocar o `Router` concreto por uma trait, com um adapter por protocolo:

```rust
#[async_trait]
pub trait Router {
    async fn devices(&self) -> Result<Vec<Device>>;
    async fn status(&self) -> Result<Status>;
    async fn traffic(&self) -> Result<Vec<Flow>>;   // novo
    async fn block(&self, mac: &str, name: &str) -> Result<()>;
    // ...
}

// Adapters:
pub struct HttpRouter { /* = o client.rs atual, generalizado */ }
pub struct SnmpRouter { /* community string, OIDs */ }
pub struct UpnpRouter  { /* SSDP + SOAP */ }
pub struct SshRouter   { /* execução de comandos de diagnóstico */ }
```

- O `client.rs` vira `HttpRouter`, sem mudar o que já funciona.
- `SnmpRouter` cobre "monitorar tráfego" sem sniffing (IF-MIB).
- `UpnpRouter` cobre descoberta e os roteadores que não têm painel útil.
- A descoberta de **qual** adapter usar vem do fingerprint (01): testa 80/443, 161, 1900, 22
  e escolhe.

## Camada 3 — Ação (módulos independentes)

Módulos que agem sobre o `Target`, paralelos ao `Router`, cada um virando abas e ferramentas.

```
src/
  router/        trait + adapters (http, snmp, upnp, ssh)
  discover.rs    ARP/mDNS/SSDP + port scan + banner    (01)
  capture.rs     libpcap + dissecação (etherparse)      (02, 05)
  mitm.rs        ARP/DNS spoofing (pnet)                (03)
  wireless.rs    monitor mode, deauth, handshake/PMKID  (04)
  harvest.rs     credenciais em claro, enumeração, PCAP (05)
```

Cada módulo tem duas faces, como hoje:

- **TUI**: uma aba no `Tab` (`app.rs`) + efeitos no `Effect` (`app.rs`) + execução no
  `runner.rs` + desenho no `ui.rs`.
- **MCP**: um bloco de `#[tool]` no `mcp.rs`, com o mesmo guardrail de confirmação do cliente.

O `net.rs` vira o ponto comum de E/S de baixo nível: além de `ping`, ganha helpers de pacote
cru, leitura de `/proc/net/arp`, e execução de subprocessos (hashcat, aircrack) no mesmo padrão
do ping.

## Ferramentas MCP propostas

| Domínio | Ferramentas |
| --- | --- |
| Descoberta | `discover_hosts`, `scan_ports`, `banner` |
| Monitoramento | `capture_packets`, `traffic_stats`, `snmp_get` |
| MITM | `arp_spoof_start`, `arp_spoof_stop`, `dns_spoof` |
| Wi-Fi | `list_aps`, `deauth`, `capture_handshake` |
| Extração | `harvest_credentials`, `extract_http_objects`, `enum_smb` |
| Roteadores | `list_devices`, `connection_status`, `block_device` (já existem, generalizados) |

Anotações do `rmcp`: manter `destructive_hint`/`read_only_hint` corretos, para o cliente MCP
pedir confirmação nas ações que interferem na rede.

## Guardrails obrigatórios

1. **Escopo explícito**: só opera contra alvo registrado como autorizado.
2. **Restauração**: MITM e spoofing, ao sair, reenviam os pares ARP verdadeiros; nada de
   derrubar a rede do cliente por abandono de estado.
3. **Limites de taxa**: scan com `--min-rate` limitado; deauth com contagem máxima.
4. **Privilégio declarado**: captura, pacote cru e modo monitor exigem root; a TUI avisa e o
   MCP responde erro claro, sem tentar elevar por conta própria.
5. **Saída segura**: capturas, hashes e dumps só na pasta ignorada (`.gitignore` já cobre).

## Roteiro em fases

1. **Descoberta passiva** (baixo risco): leitura de `/proc/net/arp`, mDNS/SSDP, ping sweep.
   Já dá valor e não interfere em nada.
2. **Abstração de roteador**: trait + `HttpRouter` (refatorar `client.rs` sem quebrar) e
   `SnmpRouter` para tráfego por interface.
3. **Captura e dissecação**: aba de tráfego com top talkers e credenciais em claro.
4. **Ofensivo ativo**: varredura de portas, depois MITM (ARP), com confirmação e restauração.
5. **Wi-Fi** (por último): depende de hardware/root, maior superfície de erro.

A ordem reflete risco: o que é passivo e reversível primeiro; o que interfere na rede do
cliente, só depois e com todos os guardrails no lugar.

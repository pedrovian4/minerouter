# 11 — Identificação de aparelhos

O roteador devolve nome (`UserDevAlias`) e `HostName`, mas muitos aparelhos chegam sem nome ou
com nome genérico ("android-abc123"). Identificar o que é cada MAC ajuda a TUI a responder
"o que é isso?" e a separar IoT de celular de TV.

## Técnicas, da mais barata à mais cara

| Técnica | Fonte | O que revela | Custo |
| --- | --- | --- | --- |
| OUI (vendor) | Prefixo do MAC (3 primeiros octetos) | Fabricante (Apple, Xiaomi, TP-Link...) | Offline, instantâneo, determinístico |
| Reverse DNS (PTR) | `nslookup`/`dig -x` no IP | Nome de host | Subprocesso, rede local |
| mDNS/SSDP | Query multicast | Nome e serviço (impressora, TV, speaker) | Rede local, pode não responder |
| Fingerprint | Portas + banners (`nmap -O`/`-sV`) | SO e serviço | Varredura ativa (Fase 1) |

## OUI primeiro

O lookup de fabricante pelo MAC é o que rende mais com menos custo: não toca na rede, é
determinístico e cobre a pergunta mais comum. Usa uma base de OUIs do IEEE (crate `mac_oui`,
completa e mantida) em vez de lista curada, para não rotular errado.

## Como entra no minerouter

- `oui::vendor(mac) -> Option<&str>` puro, testável.
- TUI: coluna "Fabricante" na aba Dispositivos (perto do MAC).
- MCP: campo `vendor` no `DeviceView` de `list_devices`.
- As demais técnicas (PTR, mDNS, fingerprint) entram junto da Fase 1 (descoberta), pois
  dependem de rede e são melhor agrupadas lá.

## Fase

Vira **Fase 8** no plano: `oui.rs` + coluna na TUI + campo no MCP. As técnicas ativas ficam
para a Fase 1.

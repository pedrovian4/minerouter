# 04 — Wi-Fi

A camada sem fio tem ataques próprios, que não existem no cabo. Exige uma placa em **modo
monitor** (injetar e capturar frames crus), o que a maioria dos chips suporta via `mac80211`.

## Modo monitor e canais

- **Managed**: modo normal de cliente.
- **Monitor**: captura todo frame no canal, incluindo os que não são para você.
- Canais 2,4 GHz (1–13) e 5 GHz. A captura ouve **um canal por vez**; para varrer, saltar de
  canal em canal (`channel hopping`).
- Frames com cabeçalho **radiotap** (taxa, sinal, canal) precedem o 802.11. O `pcap`/`tcpdump`
  com `-I` ativa o modo monitor.

**Referências**: `airmon-ng start wlan0`, `airodump-ng wlan0mon`.

## Frames que importam

| Frame | Tipo | Uso |
| --- | --- | --- |
| Beacon | mgmt | AP anuncia rede (SSID, canais, capacidades WPA) |
| Probe request/response | mgmt | Cliente pergunta "existe rede X?"; revela SSIDs procurados |
| Deauth/disassoc | mgmt | Desconectar um cliente à força |
| Data | data | Tráfego (criptografado no WPA2) |
| Handshake EAPOL | data | As 4 mensagens da autenticação WPA |

## Deauthentication

Forjar um frame de deauth com o MAC do AP para a vítima derruba a conexão dela. Usos:

- Forçar a vítima a **reautenticar**, capturando o handshake.
- Forçar a vítima a conectar num **rogue AP** (evil twin).
- Negação de serviço pura.

É trivial: o frame não é autenticado. 802.11w (management frame protection) mitiga.

**Referências**: `aireplay-ng -0 10 -a <BSSID> wlan0mon`, `mdk4 wlan0mon d`.

## Quebrando WPA/WPA2

O segredo da rede se obtém de duas formas, ambas offline depois da captura:

1. **Handshake de 4 vias (EAPOL)**: capturar a (re)autenticação de um cliente. O hash resultante
   é quebrado contra dicionário com `aircrack-ng` ou `hashcat -m 22000`.
2. **PMKID**: obtido de APs que o suportam, sem precisar de cliente conectado. O `hcxdumptool`
   extrai `RSN PMKID` direto do AP; `hashcat -m 22000` também quebra.

O ataque não é "quebrar o AES" e sim **adivinhar a senha** (dicionário/força bruta). Senha
forte = inútil tentar. WPA3 substitui o handshake por SAE (Dragonfly), eliminando esses vetores.

**Referências**: `aircrack-ng -w wordlist.txt captura.cap`,
`hcxdumptool -i wlan0mon -o dump.pcapng --enable_status=1`, `hashcat -m 22000 dump.hc22000 wordlist.txt`.

## WPS

O botão WPS (PIN de 8 dígitos) é quebrável porque o PIN é validado em duas metades. O
`reaver`/`pixiewps` explora isso. APs modernos têm lockout, o que praticamente matou o ataque,
mas ainda aparece em roteadores antigos.

## Rogue AP / Evil twin

Criar um AP com o mesmo SSID do alvo (`hostapd`), deauth a vítima do AP real e esperar ela
conectar no falso. O portal cativo falso pede a senha do Wi-Fi. Captura credenciais direto, sem
quebrar nada. É a técnica de maior rendimento em teste de Wi-Fi.

**Referências**: `hostapd` + `dnsmasq` + portal (ex.: `wifiphisher`).

## Como isso entra no minerouter

- `pcap`/`pnet_datalink` com radiotap para capturar em modo monitor; parse de beacon/deauth é
  montar frames 802.11 crus.
- TUI: aba "Wi-Fi ofensivo" com lista de APs (BSSID, canal, sinal, WPA), e ações de deauth e
  captura de handshake/PMKID.
- MCP: `list_aps()`, `deauth(bssid, count)`, `capture_handshake(bssid, seconds)`.
- Limitação prática: modo monitor depende de hardware e de root; documentar como pré-requisito.
- Saída (handshake/PMKID) vai para a pasta ignorada do `workspace/` (`.22000`, `.pcapng`),
  nunca para o repositório.

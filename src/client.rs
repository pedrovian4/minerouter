//! Cliente HTTP da interface web do EG8145X6.

use std::collections::HashMap;
use std::fmt;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Duration;

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use regex::Regex;
use reqwest::{Method, Response, Url, header};
use serde::Serialize;

use crate::jsdata::{Record, records, records_with, signature, variable};

const USER_DEVICES: &str = "/html/bbsp/common/GetLanUserDevInfo.asp";
const DEVICE_INFO: &str = "/html/ssmp/deviceinfo/deviceinfo.asp";
const OPTIC: &str = "/html/amp/opticinfo/opticinfo.asp";
const WAN_CODE: &str = "/html/bbsp/common/getWanDynamicData.asp";
const WAN_DATA: &str = "/html/bbsp/common/wan_list_cache_wan.asp";
const STATIONS: &str = "/html/amp/wlaninfo/getassociateddeviceinfo.asp";
const WLAN_LIST: &str = "/html/amp/common/wlan_list.asp";
const WLAN_BASIC: &str = "/html/amp/wlanbasic/WlanBasic.asp";
const MAC_FILTER: &str = "/html/bbsp/macfilter/macfilter.asp";
const MAIN_PAGE: &str = "/CustomApp/mainpage.asp";

const SECURITY: &str = "InternetGatewayDevice.X_HW_Security";
const TOKEN: &str = "x.X_HW_Token";

const STATION_FIELDS: [&str; 15] = [
    "domain",
    "mac",
    "uptime",
    "rx_rate",
    "tx_rate",
    "rssi",
    "noise",
    "snr",
    "quality",
    "mode",
    "wmm",
    "ps",
    "high_band",
    "ip",
    "name",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RouterError {
    /// Usuário ou senha recusados: repetir gasta uma das 3 tentativas do roteador.
    Login,
    SessionExpired,
    Other(String),
}

impl fmt::Display for RouterError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Login => "Login recusado. Confira usuário e senha: o roteador bloqueia após 3 erros.",
            Self::SessionExpired => "Sessão expirada",
            Self::Other(message) => message,
        })
    }
}

impl std::error::Error for RouterError {}

pub type Result<T> = std::result::Result<T, RouterError>;

fn fail<T>(message: impl Into<String>) -> Result<T> {
    Err(RouterError::Other(message.into()))
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Device {
    pub mac: String,
    pub name: String,
    pub kind: String,
    pub port: String,
    pub online: bool,
    pub connected: String,
    pub ips: Vec<String>,
    pub rssi: Option<i32>,
    pub rate: String,
    pub blocked: bool,
}

impl Device {
    pub fn ipv4(&self) -> Option<&str> {
        self.ips.iter().map(String::as_str).find(|ip| ip.parse::<std::net::Ipv4Addr>().is_ok())
    }

    /// Fabricante (OUI) do aparelho, se a base do IEEE reconhecer o prefixo do MAC.
    pub fn vendor(&self) -> Option<String> {
        crate::oui::vendor(&self.mac)
    }
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Wan {
    pub name: String,
    pub status: String,
    pub ip: String,
    pub gateway: String,
    pub dns: String,
    pub vlan: String,
    pub service: String,
    pub uptime: u64,
    pub error: String,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Status {
    pub model: String,
    pub firmware: String,
    pub uptime: u64,
    pub cpu: String,
    pub memory: String,
    pub optic_link: String,
    pub rx_power: Option<f64>,
    pub tx_power: Option<f64>,
    pub optic_temp: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Radio {
    pub domain: String,
    pub band: String,
    pub enabled: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Ssid {
    pub domain: String,
    pub name: String,
    pub enabled: bool,
    pub security: String,
}

struct MacFilter {
    enabled: bool,
    whitelist: bool,
    /// MAC -> domain
    entries: HashMap<String, String>,
}

pub fn normalize_mac(value: &str) -> Result<String> {
    static MAC: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(?:[0-9a-f]{2}:){5}[0-9a-f]{2}$").unwrap());
    let mac = value.trim().to_lowercase().replace('-', ":");
    if MAC.is_match(&mac) { Ok(mac) } else { fail(format!("MAC inválido: {value}")) }
}

/// Último trecho de um domain como `...Radio.2`.
pub fn instance(domain: &str) -> &str {
    domain.rsplit('.').next().unwrap_or(domain)
}

fn get(record: &Record, field: &str) -> String {
    record.get(field).cloned().unwrap_or_default()
}

fn require(record: &Record, field: &str) -> Result<String> {
    match record.get(field) {
        Some(value) => Ok(value.clone()),
        None => fail(format!("resposta do roteador sem o campo {field}")),
    }
}

fn number<T: std::str::FromStr>(value: Option<String>) -> Option<T> {
    value?.trim().parse().ok()
}

/// Agrupa por MAC, já que o roteador repete o aparelho para cada endereço IPv6.
fn parse_devices(source: &str, stations: &str) -> Result<Vec<Device>> {
    let mut devices: Vec<Device> = Vec::new();
    for r in records(source, "USERDevice") {
        let mac = require(&r, "MacAddr")?.to_lowercase();
        let index = devices.iter().position(|d| d.mac == mac).unwrap_or_else(|| {
            devices.push(Device { mac, ..Device::default() });
            devices.len() - 1
        });
        let d = &mut devices[index];
        if d.name.is_empty() {
            d.name = r.get("UserDevAlias").filter(|n| !n.is_empty()).cloned().unwrap_or_else(|| get(&r, "HostName"));
        }
        if d.kind.is_empty() {
            d.kind = get(&r, "DevType");
        }
        let online = get(&r, "DevStatus").eq_ignore_ascii_case("online");
        if online || d.port.is_empty() {
            d.port = get(&r, "Port");
        }
        d.online |= online;
        // O registro IPv4 é o que carrega o tempo de conexão confiável.
        if r.get("IpAddr").is_some_and(|ip| !ip.contains(':')) || d.connected.is_empty() {
            d.connected = get(&r, "Time");
        }
        d.ips.extend(r.get("IpAddr").filter(|ip| !ip.is_empty()).cloned());
    }
    for s in records_with(stations, "stAssociatedDevice", &STATION_FIELDS) {
        let mac = require(&s, "mac")?.to_lowercase();
        if let Some(d) = devices.iter_mut().find(|d| d.mac == mac) {
            d.rssi = Some(number(s.get("rssi").cloned()).unwrap_or(0));
            d.rate = format!("{}/{}", require(&s, "tx_rate")?, require(&s, "rx_rate")?);
        }
    }
    devices.sort_by_cached_key(|d| (!d.online, d.name.is_empty(), d.name.to_lowercase(), d.mac.clone()));
    Ok(devices)
}

fn parse_wans(code: &str, data: &str) -> Vec<Wan> {
    ["WanPPP", "WanIP"]
        .iter()
        .flat_map(|ctor| records_with(data, ctor, &signature(code, ctor)))
        .map(|r| Wan {
            name: get(&r, "Name"),
            status: get(&r, "ConnectionStatus"),
            ip: get(&r, "IPAddress"),
            gateway: get(&r, "Gateway"),
            dns: get(&r, "dnsstr"),
            vlan: get(&r, "VlanId"),
            service: get(&r, "ServiceList"),
            uptime: number(r.get("Uptime").cloned()).unwrap_or(0),
            error: get(&r, "LastConnErr"),
        })
        .collect()
}

fn parse_status(info: &str, optic: &str) -> Status {
    let first = |source, ctor| records(source, ctor).into_iter().next().unwrap_or_default();
    let (dev, opt) = (first(info, "stDeviceInfo"), first(optic, "stOpticInfo"));
    let or_unknown = |value: Option<String>| value.unwrap_or_else(|| "?".into());
    Status {
        model: or_unknown(dev.get("ModelName").cloned()),
        firmware: or_unknown(dev.get("SoftwareVersion").cloned()),
        uptime: number(variable(info, "dev_uptime")).unwrap_or(0),
        cpu: or_unknown(variable(info, "cpuUsed")),
        memory: or_unknown(variable(info, "memUsed")),
        optic_link: or_unknown(opt.get("LinkStatus").cloned()),
        rx_power: number(opt.get("revOpticPower").cloned()),
        tx_power: number(opt.get("transOpticPower").cloned()),
        optic_temp: or_unknown(opt.get("temperature").cloned()),
    }
}

/// O firmware repete registros; vale a posição do primeiro e o conteúdo do último.
fn unique_by<T>(items: impl IntoIterator<Item = T>, key: impl Fn(&T) -> &str) -> Vec<T> {
    let mut unique: Vec<T> = Vec::new();
    for item in items {
        match unique.iter().position(|u| key(u) == key(&item)) {
            Some(i) => unique[i] = item,
            None => unique.push(item),
        }
    }
    unique
}

fn parse_radios(source: &str) -> Result<Vec<Radio>> {
    let radios = records(source, "stRadio")
        .iter()
        .map(|r| {
            Ok(Radio {
                domain: require(r, "domain")?,
                band: require(r, "OperatingFrequencyBand")?,
                enabled: require(r, "Enable")? == "1",
            })
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(unique_by(radios, |r| &r.domain))
}

fn parse_ssids(source: &str) -> Result<Vec<Ssid>> {
    let ssids = records(source, "stWlan")
        .iter()
        .filter(|r| r.get("ssid").is_some_and(|s| !s.is_empty()))
        .map(|r| {
            Ok(Ssid {
                domain: require(r, "domain")?,
                name: get(r, "ssid"),
                enabled: get(r, "enable") == "1",
                security: get(r, "BeaconType"),
            })
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(unique_by(ssids, |s| &s.domain))
}

fn parse_mac_filter(source: &str) -> Result<MacFilter> {
    let is_one = |name| variable(source, name).as_deref() == Some("1");
    Ok(MacFilter {
        enabled: is_one("enableFilter"),
        whitelist: is_one("Mode"),
        entries: records(source, "stMacFilter")
            .iter()
            .filter(|r| r.get("MACAddress").is_some_and(|m| !m.is_empty()))
            .map(|r| Ok((get(r, "MACAddress").to_lowercase(), require(r, "domain")?)))
            .collect::<Result<_>>()?,
    })
}

#[derive(Default)]
struct Session {
    cookie: String,
    credentials: Option<(String, String)>,
}

struct Inner {
    base: String,
    http: reqwest::Client,
    session: Mutex<Session>,
    login_lock: tokio::sync::Mutex<()>,
    write_lock: tokio::sync::Mutex<()>,
}

/// Clonar é barato e compartilha a mesma sessão.
#[derive(Clone)]
pub struct Router(Arc<Inner>);

type Form<'a> = &'a [(&'a str, &'a str)];

impl Router {
    pub fn new(host: &str) -> Result<Self> {
        let base = if host.contains("://") { host.to_string() } else { format!("http://{host}") };
        let base = base.trim_end_matches('/').to_string();
        let timeout = Duration::from_secs(20);
        let http = reqwest::Client::builder()
            // A senha não pode passar por um proxy do ambiente.
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .http1_title_case_headers()
            .connect_timeout(timeout)
            .read_timeout(timeout)
            .build();
        match (Url::parse(&base), http) {
            (Ok(_), Ok(http)) => Ok(Self(Arc::new(Inner {
                base,
                http,
                session: Mutex::default(),
                login_lock: Default::default(),
                write_lock: Default::default(),
            }))),
            _ => fail(format!("Endereço inválido: {host}")),
        }
    }

    pub fn base(&self) -> &str {
        &self.0.base
    }

    pub fn same_session(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }

    fn session(&self) -> std::sync::MutexGuard<'_, Session> {
        self.0.session.lock().unwrap_or_else(|e| e.into_inner())
    }

    async fn send(&self, method: Method, path: &str, form: Form<'_>, cookie: &str) -> Result<Response> {
        let base = &self.0.base;
        let mut request = self
            .0
            .http
            .request(method.clone(), format!("{base}{path}"))
            .header(header::REFERER, format!("{base}/index.asp"));
        // O cookie do firmware é fora do padrão, daí o cabeçalho montado na mão.
        if !cookie.is_empty() {
            request = request.header(header::COOKIE, cookie);
        }
        if !form.is_empty() {
            request = request.form(form);
        } else if method == Method::POST {
            request = request.header(header::CONTENT_LENGTH, 0);
        }
        let response = request.send().await.map_err(|e| self.no_response(&e))?;
        let status = response.status().as_u16();
        if status >= 400 {
            return fail(format!("HTTP {status} em {}", path.split('?').next().unwrap_or(path)));
        }
        Ok(response)
    }

    fn no_response(&self, error: &reqwest::Error) -> RouterError {
        let reason = if error.is_timeout() {
            "tempo esgotado"
        } else if error.is_connect() {
            "não foi possível conectar"
        } else {
            "conexão interrompida"
        };
        RouterError::Other(format!("Sem resposta de {}: {reason}", self.0.base))
    }

    async fn text(&self, response: Response) -> Result<String> {
        let body = response.bytes().await.map_err(|e| self.no_response(&e))?;
        Ok(String::from_utf8_lossy(&body).trim_start_matches('\u{feff}').to_string())
    }

    pub async fn login(&self, user: &str, password: &str) -> Result<()> {
        static ACCEPTED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"pageName\s*=\s*'index\.asp'").unwrap());
        let token = self.text(self.send(Method::POST, "/asp/GetRandCount.asp", &[], "").await?).await?;
        let form = [
            ("UserName", user),
            ("PassWord", &BASE64_STANDARD.encode(password)),
            ("Language", "english"),
            (TOKEN, token.trim()),
        ];
        let response = self.send(Method::POST, "/login.cgi", &form, "Cookie=body:Language:english:id=-1").await?;
        let cookie = response
            .headers()
            .get(header::SET_COOKIE)
            .map(|v| String::from_utf8_lossy(v.as_bytes()).split(';').next().unwrap_or_default().to_string())
            .unwrap_or_default();
        let accepted = ACCEPTED.is_match(&self.text(response).await?);
        let mut session = self.session();
        if !cookie.contains("sid=") || !accepted {
            session.credentials = None;
            return Err(RouterError::Login);
        }
        *session = Session { cookie, credentials: Some((user.into(), password.into())) };
        Ok(())
    }

    async fn authed(&self, method: Method, path: &str, form: Form<'_>) -> Result<String> {
        static EXPIRED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"pageName\s*=\s*'/'").unwrap());
        let cookie = self.session().cookie.clone();
        let text = self.text(self.send(method, path, form, &cookie).await?).await?;
        // Sessão vencida devolve HTTP 200 com um redirecionamento para "/".
        if text.len() < 4000 && EXPIRED.is_match(&text) {
            return Err(RouterError::SessionExpired);
        }
        Ok(text)
    }

    async fn fetch(&self, path: &str) -> Result<String> {
        self.fetch_with(Method::GET, path).await
    }

    async fn fetch_with(&self, method: Method, path: &str) -> Result<String> {
        let used = self.session().cookie.clone();
        match self.authed(method.clone(), path, &[]).await {
            Err(RouterError::SessionExpired) => {}
            result => return result,
        }
        // Em tarefa própria: se quem pediu a leitura desistir no meio, uma senha recusada
        // ainda precisa ser registrada, senão a próxima leitura gastaria outra tentativa.
        let router = self.clone();
        let login = tokio::spawn(async move { router.renew(&used).await });
        login.await.map_err(|_| RouterError::SessionExpired)??;
        self.authed(method, path, &[]).await
    }

    /// Refaz o login se `used` ainda for o cookie atual. Várias leituras vencem juntas; só a
    /// primeira chega ao roteador.
    async fn renew(&self, used: &str) -> Result<()> {
        let _guard = self.0.login_lock.lock().await;
        let credentials = {
            let session = self.session();
            if session.cookie != used {
                return Ok(());
            }
            session.credentials.clone()
        };
        // Sem credenciais, o roteador já recusou este login.
        let (user, password) = credentials.ok_or(RouterError::Login)?;
        self.login(&user, &password).await
    }

    /// Pega um token novo na página de origem e envia. Escritas nunca são repetidas.
    async fn write(&self, action: &str, page: &str, form: Form<'_>) -> Result<()> {
        static WRITE_TOKEN: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r#"id=["']hwonttoken["']\s+value=["']([0-9a-f]+)"#).unwrap());
        let _guard = self.0.write_lock.lock().await;
        let source = self.fetch(page).await?;
        let Some(token) = WRITE_TOKEN.captures(&source) else {
            return fail("O roteador não forneceu o token de escrita");
        };
        let form = [form, &[(TOKEN, &token[1])]].concat();
        self.authed(Method::POST, action, &form).await?;
        Ok(())
    }

    // `join!` em vez de `try_join!`: um erro não pode cancelar o login refeito por outra leitura.

    pub async fn devices(&self) -> Result<Vec<Device>> {
        let (source, stations, filter) =
            tokio::join!(self.fetch(USER_DEVICES), self.fetch_with(Method::POST, STATIONS), self.mac_filter());
        let mut devices = parse_devices(&source?, &stations?)?;
        let filter = filter?;
        if filter.enabled && !filter.whitelist {
            for d in &mut devices {
                d.blocked = filter.entries.contains_key(&d.mac);
            }
        }
        Ok(devices)
    }

    pub async fn status(&self) -> Result<Status> {
        let (info, optic) = tokio::join!(self.fetch(DEVICE_INFO), self.fetch(OPTIC));
        Ok(parse_status(&info?, &optic?))
    }

    pub async fn wans(&self) -> Result<Vec<Wan>> {
        let (code, data) = tokio::join!(self.fetch(WAN_CODE), self.fetch(WAN_DATA));
        Ok(parse_wans(&code?, &data?))
    }

    pub async fn wifi(&self) -> Result<(Vec<Radio>, Vec<Ssid>)> {
        let basic = format!("{WLAN_BASIC}?2G");
        let (radios, basic) = tokio::join!(self.fetch(WLAN_LIST), self.fetch(&basic));
        Ok((parse_radios(&radios?)?, parse_ssids(&basic?)?))
    }

    async fn mac_filter(&self) -> Result<MacFilter> {
        parse_mac_filter(&self.fetch(MAC_FILTER).await?)
    }

    /// Na lista branca, incluir um MAC libera em vez de bloquear.
    async fn blacklist(&self) -> Result<MacFilter> {
        let filter = self.mac_filter().await?;
        if filter.whitelist {
            return fail("O filtro MAC está em modo lista branca; ajuste no painel web");
        }
        Ok(filter)
    }

    pub async fn block(&self, mac: &str, name: &str) -> Result<()> {
        let mac = normalize_mac(mac)?;
        let current = self.blacklist().await?;
        let request_file = &MAC_FILTER[1..];
        if !current.entries.contains_key(&mac) {
            let alias: String = name.chars().take(64).collect();
            self.write(
                &format!("/html/bbsp/macfilter/add.cgi?x={SECURITY}.MacFilter&RequestFile={request_file}"),
                MAC_FILTER,
                &[("x.SourceMACAddress", &mac), ("x.DeviceAlias", &alias)],
            )
            .await?;
        }
        if !current.enabled {
            self.write(
                &format!("/html/bbsp/macfilter/set.cgi?x={SECURITY}&RequestFile={request_file}"),
                MAC_FILTER,
                &[("x.MacFilterRight", "1")],
            )
            .await?;
        }
        let after = self.mac_filter().await?;
        if !after.entries.contains_key(&mac) || !after.enabled {
            return fail("O roteador não confirmou o bloqueio");
        }
        Ok(())
    }

    pub async fn unblock(&self, mac: &str) -> Result<()> {
        let mac = normalize_mac(mac)?;
        let current = self.blacklist().await?;
        if let Some(domain) = current.entries.get(&mac) {
            let request_file = &MAC_FILTER[1..];
            self.write(
                &format!("/html/bbsp/macfilter/del.cgi?x={SECURITY}.MacFilter&RequestFile={request_file}"),
                MAC_FILTER,
                &[(domain, "")],
            )
            .await?;
            if self.mac_filter().await?.entries.contains_key(&mac) {
                return fail("O roteador não confirmou o desbloqueio");
            }
        }
        Ok(())
    }

    pub async fn set_radio(&self, radio: &Radio, enabled: bool) -> Result<()> {
        let page = format!("{WLAN_BASIC}?{}", if radio.band.starts_with('5') { "5G" } else { "2G" });
        let value = if enabled { "1" } else { "0" };
        let source = self.fetch(&page).await?;
        let mut target = format!("y={}", radio.domain);
        if variable(&source, "HilinkStart").as_deref() == Some("1") {
            target = format!("x=InternetGatewayDevice.X_HW_DEBUG.AMP.SetWifiCoverEnable&{target}");
        }
        self.write(
            &format!("/html/amp/wlanbasic/set.cgi?{target}&RequestFile={}", &WLAN_BASIC[1..]),
            &page,
            &[("x.Enable", value), ("x.RadioInst", instance(&radio.domain)), ("y.Enable", value)],
        )
        .await
    }

    pub async fn reboot(&self) -> Result<()> {
        self.write(
            "/CustomApp/set.cgi?x=InternetGatewayDevice.X_HW_DEBUG.SMP.DM.ResetBoard\
             &RequestFile=../CustomApp/mainpage.asp",
            MAIN_PAGE,
            &[],
        )
        .await
    }

    /// Encerra a sessão no roteador, que aceita poucos logins simultâneos.
    pub async fn close(&self) {
        if !self.session().cookie.is_empty() {
            // Se o roteador não responder, a sessão vence sozinha.
            let _ = tokio::time::timeout(Duration::from_secs(5), self.logout()).await;
        }
        *self.session() = Session::default();
    }

    async fn logout(&self) -> Result<()> {
        let token = self.authed(Method::POST, "/html/ssmp/common/GetRandToken.asp", &[]).await?;
        self.authed(Method::POST, "/logout.cgi?RequestFile=html/logout.html", &[(TOKEN, token.trim())]).await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn devices_are_grouped_by_mac_with_signal() {
        let devices =
            parse_devices(include_str!("../tests/fixtures/devices.js"), include_str!("../tests/fixtures/stations.js"))
                .unwrap();
        let [tv, pc] = &devices[..] else { panic!("{devices:?}") };
        assert_eq!((tv.name.as_str(), tv.ipv4(), tv.ips.len()), ("TV da sala", Some("192.168.18.20"), 2));
        assert_eq!((tv.rssi, tv.rate.as_str(), tv.connected.as_str()), (Some(-52), "72/65", "1:02"));
        assert!(tv.online && !pc.online && pc.rssi.is_none());
    }

    #[test]
    fn changed_format_is_an_error() {
        assert!(parse_devices(r#"new USERDevice("a","b")"#, "").is_err());
    }

    #[test]
    fn status_and_wans() {
        let s = parse_status(
            r#"function stDeviceInfo(domain,ModelName,SoftwareVersion){} new stDeviceInfo("d","EG8145X6-10","V5")
               var dev_uptime = '90061'; var cpuUsed = '8%';"#,
            r#"function stOpticInfo(domain,LinkStatus,transOpticPower,revOpticPower,temperature){}
               new stOpticInfo("d","ok"," 2.05","\x2d19.40","--")"#,
        );
        assert_eq!((s.model.as_str(), s.uptime, s.cpu.as_str(), s.memory.as_str()), ("EG8145X6-10", 90061, "8%", "?"));
        assert_eq!((s.rx_power, s.tx_power), (Some(-19.4), Some(2.05)));

        let wans = parse_wans(
            "function WanIP(domain,Name,ConnectionStatus,Uptime){} function WanPPP(domain,Name,Uptime){}",
            r#"new WanIP("d","VOIP","Connected","60"), new WanPPP("d","INTERNET","x")"#,
        );
        assert_eq!(
            wans.iter().map(|w| (w.name.as_str(), w.uptime)).collect::<Vec<_>>(),
            [("INTERNET", 0), ("VOIP", 60)]
        );
    }

    #[test]
    fn repeated_radios_and_nameless_ssids() {
        let radios = parse_radios(
            r#"function stRadio(domain,OperatingFrequencyBand,Enable){}
               new stRadio("R.1","2.4GHz","1") new stRadio("R.2","5GHz","1") new stRadio("R.1","2.4GHz","0")"#,
        )
        .unwrap();
        assert_eq!(
            radios.iter().map(|r| (r.band.as_str(), r.enabled)).collect::<Vec<_>>(),
            [("2.4GHz", false), ("5GHz", true)]
        );
        let ssids = parse_ssids(
            r#"function stWlan(domain,ssid,enable,BeaconType){} new stWlan("W.1","casa","1","11i") new stWlan("W.2","","0","")"#,
        )
        .unwrap();
        assert_eq!(ssids.len(), 1);
    }

    #[test]
    fn empty_mac_filter() {
        let src = r#"function stMacFilter(domain,MACAddress,DeviceAlias){} new stMacFilter("","","")"#;
        assert!(parse_mac_filter(src).unwrap().entries.is_empty());
    }

    #[test]
    fn mac_is_validated() {
        assert_eq!(normalize_mac(" AA-BB-CC-00-00-01 ").unwrap(), "aa:bb:cc:00:00:01");
        assert!(normalize_mac("aa:bb:cc:00:00:01&x=1").is_err());
    }
}

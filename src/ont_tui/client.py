"""Cliente HTTP da interface web do EG8145X6."""

import asyncio
import base64
import re
from dataclasses import dataclass, field

import httpx

from .jsdata import records, signature, variable

USER_DEVICES = "/html/bbsp/common/GetLanUserDevInfo.asp"
DEVICE_INFO = "/html/ssmp/deviceinfo/deviceinfo.asp"
OPTIC = "/html/amp/opticinfo/opticinfo.asp"
WAN_CODE = "/html/bbsp/common/getWanDynamicData.asp"
WAN_DATA = "/html/bbsp/common/wan_list_cache_wan.asp"
STATIONS = "/html/amp/wlaninfo/getassociateddeviceinfo.asp"
WLAN_LIST = "/html/amp/common/wlan_list.asp"
WLAN_BASIC = "/html/amp/wlanbasic/WlanBasic.asp"
MAC_FILTER = "/html/bbsp/macfilter/macfilter.asp"
MAIN_PAGE = "/CustomApp/mainpage.asp"

SECURITY = "InternetGatewayDevice.X_HW_Security"

STATION_FIELDS = [
    "domain", "mac", "uptime", "rx_rate", "tx_rate", "rssi", "noise", "snr",
    "quality", "mode", "wmm", "ps", "high_band", "ip", "name",
]  # fmt: skip

MAC_RE = re.compile(r"(?:[0-9a-f]{2}:){5}[0-9a-f]{2}")


class RouterError(Exception):
    pass


class LoginError(RouterError):
    pass


class SessionExpired(RouterError):
    pass


@dataclass
class Device:
    mac: str
    name: str = ""
    kind: str = ""
    port: str = ""
    online: bool = False
    connected: str = ""
    ips: list[str] = field(default_factory=list)
    rssi: int | None = None
    rate: str = ""
    blocked: bool = False

    @property
    def ipv4(self) -> str:
        return next((ip for ip in self.ips if ":" not in ip), "")


@dataclass
class Wan:
    name: str
    status: str
    ip: str
    gateway: str
    dns: str
    vlan: str
    service: str
    uptime: int
    error: str


@dataclass
class Status:
    model: str
    firmware: str
    uptime: int
    cpu: str
    memory: str
    optic_link: str
    rx_power: float | None
    tx_power: float | None
    optic_temp: str


@dataclass
class Radio:
    domain: str
    band: str
    enabled: bool


@dataclass
class Ssid:
    domain: str
    name: str
    enabled: bool
    security: str


@dataclass
class MacFilter:
    enabled: bool
    whitelist: bool
    entries: dict[str, str]  # mac -> domain


def normalize_mac(value: str) -> str:
    mac = value.strip().lower().replace("-", ":")
    if not MAC_RE.fullmatch(mac):
        raise RouterError(f"MAC inválido: {value}")
    return mac


def _int(value: str | None) -> int:
    try:
        return int(value or 0)
    except ValueError:
        return 0


def _float(value: str | None) -> float | None:
    try:
        return float(value or "")
    except ValueError:
        return None


def parse_devices(source: str, stations: str = "") -> list[Device]:
    """Agrupa por MAC, já que o roteador repete o aparelho para cada endereço IPv6."""
    devices: dict[str, Device] = {}
    for r in records(source, "USERDevice"):
        mac = r["MacAddr"].lower()
        d = devices.setdefault(mac, Device(mac))
        d.name = d.name or r.get("UserDevAlias", "") or r.get("HostName", "")
        d.kind = d.kind or r.get("DevType", "")
        if r.get("IpAddr"):
            d.ips.append(r["IpAddr"])
        online = r.get("DevStatus", "").lower() == "online"
        if online or not d.port:
            d.port = r.get("Port", "")
        d.online = d.online or online
        # O registro IPv4 é o que carrega o tempo de conexão confiável.
        if ":" not in r.get("IpAddr", ":") or not d.connected:
            d.connected = r.get("Time", "")
    for s in records(stations, "stAssociatedDevice", STATION_FIELDS):
        if d := devices.get(s["mac"].lower()):
            d.rssi = _int(s["rssi"])
            d.rate = f"{s['tx_rate']}/{s['rx_rate']}"
    return sorted(devices.values(), key=lambda d: (not d.online, d.name.lower() or "~", d.mac))


def parse_wans(code: str, data: str) -> list[Wan]:
    wans = []
    for ctor in ("WanPPP", "WanIP"):
        for r in records(data, ctor, signature(code, ctor)):
            wans.append(
                Wan(
                    name=r.get("Name", ""),
                    status=r.get("ConnectionStatus", ""),
                    ip=r.get("IPAddress", ""),
                    gateway=r.get("Gateway", ""),
                    dns=r.get("dnsstr", ""),
                    vlan=r.get("VlanId", ""),
                    service=r.get("ServiceList", ""),
                    uptime=_int(r.get("Uptime")),
                    error=r.get("LastConnErr", ""),
                )
            )
    return wans


def parse_status(info: str, optic: str) -> Status:
    dev = next(iter(records(info, "stDeviceInfo")), {})
    opt = next(iter(records(optic, "stOpticInfo")), {})
    return Status(
        model=dev.get("ModelName", "?"),
        firmware=dev.get("SoftwareVersion", "?"),
        uptime=_int(variable(info, "dev_uptime")),
        cpu=variable(info, "cpuUsed") or "?",
        memory=variable(info, "memUsed") or "?",
        optic_link=opt.get("LinkStatus", "?"),
        rx_power=_float(opt.get("revOpticPower")),
        tx_power=_float(opt.get("transOpticPower")),
        optic_temp=opt.get("temperature", "?"),
    )


def parse_radios(source: str) -> list[Radio]:
    unique = {r["domain"]: r for r in records(source, "stRadio")}
    return [
        Radio(d, r["OperatingFrequencyBand"], r["Enable"] == "1") for d, r in unique.items()
    ]


def parse_ssids(source: str) -> list[Ssid]:
    unique = {r["domain"]: r for r in records(source, "stWlan") if r.get("ssid")}
    return [
        Ssid(d, r["ssid"], r.get("enable") == "1", r.get("BeaconType", ""))
        for d, r in unique.items()
    ]


def parse_mac_filter(source: str) -> MacFilter:
    return MacFilter(
        enabled=variable(source, "enableFilter") == "1",
        whitelist=variable(source, "Mode") == "1",
        entries={
            r["MACAddress"].lower(): r["domain"]
            for r in records(source, "stMacFilter")
            if r.get("MACAddress")
        },
    )


class Router:
    def __init__(self, host: str, transport: httpx.AsyncBaseTransport | None = None):
        base = host if "://" in host else f"http://{host}"
        self.base = base.rstrip("/")
        # trust_env=False: a senha não pode passar por um proxy do ambiente.
        self._http = httpx.AsyncClient(
            base_url=self.base, timeout=20, transport=transport, trust_env=False
        )
        self._cookie = ""
        self._credentials: tuple[str, str] | None = None
        self._login_lock = asyncio.Lock()
        self._write_lock = asyncio.Lock()

    async def _send(self, method: str, path: str, data: dict | None = None, cookie: str = "") -> httpx.Response:
        # O cookie do firmware é fora do padrão, daí o cabeçalho montado na mão.
        self._http.cookies.clear()
        headers = {"Referer": f"{self.base}/index.asp"}
        if cookie:
            headers["Cookie"] = cookie
        try:
            response = await self._http.request(method, path, data=data, headers=headers)
        except httpx.HTTPError as e:
            raise RouterError(f"Sem resposta de {self.base}: {type(e).__name__}") from e
        if response.status_code >= 400:
            raise RouterError(f"HTTP {response.status_code} em {path.split('?')[0]}")
        return response

    @staticmethod
    def _text(response: httpx.Response) -> str:
        return response.content.decode("utf-8", "replace").lstrip("\ufeff")

    async def login(self, user: str, password: str) -> None:
        token = self._text(await self._send("POST", "/asp/GetRandCount.asp")).strip()
        response = await self._send(
            "POST",
            "/login.cgi",
            {
                "UserName": user,
                "PassWord": base64.b64encode(password.encode()).decode(),
                "Language": "english",
                "x.X_HW_Token": token,
            },
            cookie="Cookie=body:Language:english:id=-1",
        )
        cookie = response.headers.get("set-cookie", "").split(";")[0]
        if "sid=" not in cookie or not re.search(r"pageName\s*=\s*'index\.asp'", self._text(response)):
            self._credentials = None
            raise LoginError(
                "Login recusado. Confira usuário e senha: o roteador bloqueia após 3 erros."
            )
        self._cookie = cookie
        self._credentials = (user, password)

    async def _authed(self, method: str, path: str, data: dict | None = None) -> str:
        text = self._text(await self._send(method, path, data, self._cookie))
        # Sessão vencida devolve HTTP 200 com um redirecionamento para "/".
        if len(text) < 4000 and re.search(r"pageName\s*=\s*'/'", text):
            raise SessionExpired("Sessão expirada")
        return text

    async def fetch(self, path: str, method: str = "GET") -> str:
        used = self._cookie
        try:
            return await self._authed(method, path)
        except SessionExpired:
            async with self._login_lock:
                # Várias leituras vencem juntas; só a primeira refaz o login.
                if self._cookie == used:
                    if not self._credentials:
                        raise
                    await self.login(*self._credentials)
            return await self._authed(method, path)

    async def _write(self, action: str, page: str, data: dict[str, str]) -> None:
        """Pega um token novo na página de origem e envia. Escritas nunca são repetidas."""
        async with self._write_lock:
            source = await self.fetch(page)
            m = re.search(r"""id=["']hwonttoken["']\s+value=["']([0-9a-f]+)""", source)
            if not m:
                raise RouterError("O roteador não forneceu o token de escrita")
            await self._authed("POST", action, {**data, "x.X_HW_Token": m[1]})

    async def devices(self) -> list[Device]:
        source, stations, mac_filter = await asyncio.gather(
            self.fetch(USER_DEVICES), self.fetch(STATIONS, "POST"), self.mac_filter()
        )
        devices = parse_devices(source, stations)
        if mac_filter.enabled and not mac_filter.whitelist:
            for d in devices:
                d.blocked = d.mac in mac_filter.entries
        return devices

    async def status(self) -> Status:
        return parse_status(*await asyncio.gather(self.fetch(DEVICE_INFO), self.fetch(OPTIC)))

    async def wans(self) -> list[Wan]:
        return parse_wans(*await asyncio.gather(self.fetch(WAN_CODE), self.fetch(WAN_DATA)))

    async def wifi(self) -> tuple[list[Radio], list[Ssid]]:
        radios, basic = await asyncio.gather(
            self.fetch(WLAN_LIST), self.fetch(f"{WLAN_BASIC}?2G")
        )
        return parse_radios(radios), parse_ssids(basic)

    async def mac_filter(self) -> MacFilter:
        return parse_mac_filter(await self.fetch(MAC_FILTER))

    async def block(self, mac: str, name: str = "") -> None:
        mac = normalize_mac(mac)
        current = await self.mac_filter()
        # Na lista branca, incluir um MAC libera em vez de bloquear.
        if current.whitelist:
            raise RouterError("O filtro MAC está em modo lista branca; ajuste no painel web")
        request_file = f"RequestFile={MAC_FILTER[1:]}"
        if mac not in current.entries:
            await self._write(
                f"/html/bbsp/macfilter/add.cgi?x={SECURITY}.MacFilter&{request_file}",
                MAC_FILTER,
                {"x.SourceMACAddress": mac, "x.DeviceAlias": name[:64]},
            )
        if not current.enabled:
            await self._write(
                f"/html/bbsp/macfilter/set.cgi?x={SECURITY}&{request_file}",
                MAC_FILTER,
                {"x.MacFilterRight": "1"},
            )
        after = await self.mac_filter()
        if mac not in after.entries or not after.enabled:
            raise RouterError("O roteador não confirmou o bloqueio")

    async def unblock(self, mac: str) -> None:
        mac = normalize_mac(mac)
        current = await self.mac_filter()
        if current.whitelist:
            raise RouterError("O filtro MAC está em modo lista branca; ajuste no painel web")
        if domain := current.entries.get(mac):
            await self._write(
                f"/html/bbsp/macfilter/del.cgi?x={SECURITY}.MacFilter&RequestFile={MAC_FILTER[1:]}",
                MAC_FILTER,
                {domain: ""},
            )
            if mac in (await self.mac_filter()).entries:
                raise RouterError("O roteador não confirmou o desbloqueio")

    async def set_radio(self, radio: Radio, enabled: bool) -> None:
        page = f"{WLAN_BASIC}?{'5G' if radio.band.startswith('5') else '2G'}"
        value = "1" if enabled else "0"
        source = await self.fetch(page)
        target = f"y={radio.domain}"
        if variable(source, "HilinkStart") == "1":
            target = f"x=InternetGatewayDevice.X_HW_DEBUG.AMP.SetWifiCoverEnable&{target}"
        await self._write(
            f"/html/amp/wlanbasic/set.cgi?{target}&RequestFile={WLAN_BASIC[1:]}",
            page,
            {"x.Enable": value, "x.RadioInst": radio.domain.rsplit(".", 1)[-1], "y.Enable": value},
        )

    async def reboot(self) -> None:
        await self._write(
            "/CustomApp/set.cgi?x=InternetGatewayDevice.X_HW_DEBUG.SMP.DM.ResetBoard"
            "&RequestFile=../CustomApp/mainpage.asp",
            MAIN_PAGE,
            {},
        )

    async def close(self) -> None:
        """Encerra a sessão no roteador, que aceita poucos logins simultâneos."""
        try:
            if self._cookie:
                token = await self._authed("POST", "/html/ssmp/common/GetRandToken.asp")
                await self._authed(
                    "POST",
                    "/logout.cgi?RequestFile=html/logout.html",
                    {"x.X_HW_Token": token.strip()},
                )
        except RouterError:
            pass
        finally:
            self._cookie, self._credentials = "", None
            await self._http.aclose()

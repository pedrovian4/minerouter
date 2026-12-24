import base64
from urllib.parse import parse_qs

import httpx
import pytest

from ont_tui import app as app_module
from ont_tui.app import Confirm, LoginScreen, MainScreen, OntApp
from ont_tui.client import LoginError, Radio, Router, RouterError, parse_devices, parse_mac_filter
from ont_tui.jsdata import records, unescape, variable
from ont_tui.net import summarize_ping
from textual.widgets import Checkbox, DataTable, Input, TabbedContent

EXPIRED = "<script>var pageName = '/';top.location.replace(pageName);</script>"
USER_DEV = """\ufefffunction USERDevice(Domain,IpAddr,MacAddr,Port,IpType,DevType,DevStatus,PortType,Time,HostName)
{ this.Domain = Domain; }
new Array(
new USERDevice("d.1","192\\x2e168\\x2e18\\x2e20","aa:bb:cc:00:00:01","SSID1","DHCP","","Online","WIFI","1:02","TV\\x20da\\x20sala"),
new USERDevice("d.2","2001:db8::1","aa:bb:cc:00:00:01","SSID1","","","Online","WIFI","0:01","TV"),
new USERDevice("d.3","192.168.18.21","aa:bb:cc:00:00:02","LAN4","DHCP","","Offline","ETH","0:00","pc"),null);"""
STATIONS = """function() { return new Array(new stAssociatedDevice("d","AA\\x3aBB\\x3aCC\\x3a00\\x3a00\\x3a01",
"510","65","72","\\x2d52","\\x2d92","40","42","11bgn","0","0","0","192.168.18.20","TV","1"),null); }"""


class FakeRouter:
    """Imita o firmware: token de uso único e sessão vencida com HTTP 200."""

    def __init__(self, whitelist=False):
        self.sid, self.logins, self.token = 0, 0, 0
        self.filter: dict[str, str] = {}
        self.whitelist, self.posts = whitelist, []

    def __call__(self, request: httpx.Request) -> httpx.Response:
        path, body = request.url.path, parse_qs(request.content.decode(), keep_blank_values=True)
        if path == "/asp/GetRandCount.asp":
            return httpx.Response(200, text="\ufeffabc\r\n")
        if path == "/login.cgi":
            self.logins += 1
            assert body["x.X_HW_Token"] == ["abc"]
            if base64.b64decode(body["PassWord"][0]) != "s&nh@#ç".encode():
                return httpx.Response(200, text="<html>login</html>")
            self.sid += 1
            return httpx.Response(
                200,
                headers={"Set-cookie": f"Cookie=sid={self.sid}:Language:english:id=1;path=/;HttpOnly"},
                text="var pageName = 'index.asp';",
            )
        if f"sid={self.sid}:" not in request.headers.get("cookie", ""):
            return httpx.Response(200, text=EXPIRED)
        if path.endswith(".cgi"):
            self.posts.append((path, dict(request.url.params), body))
            if "logout" in path:
                return httpx.Response(200)
            assert body.pop("x.X_HW_Token") == [f"{self.token:04x}"]
            if path.endswith("add.cgi"):
                self.filter[body["x.SourceMACAddress"][0]] = "F.1"
            if path.endswith("del.cgi"):
                self.filter = {m: d for m, d in self.filter.items() if d not in body}
            return httpx.Response(200)
        if path.endswith("GetLanUserDevInfo.asp"):
            return httpx.Response(200, text=USER_DEV)
        if path.endswith("getassociateddeviceinfo.asp"):
            return httpx.Response(200, text=STATIONS)
        self.token += 1
        rows = "".join(f'new stMacFilter("{d}","{m}","x"),' for m, d in self.filter.items())
        return httpx.Response(
            200,
            text="function stMacFilter(domain,MACAddress,DeviceAlias){}\n"
            f"var enableFilter = '1'; var Mode = '{int(self.whitelist)}'; var HilinkStart = '1';\n"
            f'{rows} <input id="hwonttoken" value="{self.token:04x}">',
        )


async def connect(fake: FakeRouter) -> Router:
    router = Router("192.168.18.1", httpx.MockTransport(fake))
    await router.login("admin", "s&nh@#ç")
    return router


def test_parser():
    assert unescape(r"Jo\xc3\xa3o\x27s") == "João's"
    src = """function P(a, b,\n c) {} new P("x,)\\"y", 'z', 3), new P(var1 + 1)"""
    assert records(src, "P") == [{"a": 'x,)"y', "b": "z", "c": "3"}]
    assert variable("var up = '10'; var up = '';", "up") == "10"


def test_devices_are_grouped_by_mac_with_signal():
    tv, pc = parse_devices(USER_DEV, STATIONS)
    assert (tv.name, tv.ipv4, len(tv.ips), tv.rssi, tv.connected) == ("TV da sala", "192.168.18.20", 2, -52, "1:02")
    assert tv.online and not pc.online and pc.rssi is None


def test_empty_mac_filter():
    src = """function stMacFilter(domain,MACAddress,DeviceAlias){} new stMacFilter("","","")"""
    assert parse_mac_filter(src).entries == {}


def test_ping_summary():
    out = "5 packets transmitted, 5 received, 0% packet loss\nrtt min/avg/max/mdev = 3.9/487.0/1065.3/388.7 ms"
    assert summarize_ping(out) == "perda 0%, média 487 ms, pico 1065 ms"
    assert "sem resposta" in summarize_ping("100% packet loss")


async def test_wrong_password_is_not_retried():
    fake = FakeRouter()
    router = Router("192.168.18.1", httpx.MockTransport(fake))
    with pytest.raises(LoginError):
        await router.login("admin", "errada")
    assert fake.logins == 1


async def test_expired_session_logs_in_once():
    fake = FakeRouter()
    router = await connect(fake)
    fake.sid += 1
    assert len(await router.devices()) == 2
    assert fake.logins == 2


async def test_block_and_unblock():
    fake = FakeRouter()
    router = await connect(fake)
    await router.block("AA-BB-CC-00-00-01", "TV")
    assert next(d for d in await router.devices() if d.name == "TV da sala").blocked
    await router.unblock("aa:bb:cc:00:00:01")
    assert fake.filter == {}


async def test_block_refuses_whitelist_mode():
    fake = FakeRouter(whitelist=True)
    router = await connect(fake)
    with pytest.raises(RouterError, match="lista branca"):
        await router.block("aa:bb:cc:00:00:01")
    assert fake.posts == []


async def test_radio_request():
    fake = FakeRouter()
    router = await connect(fake)
    await router.set_radio(Radio("InternetGatewayDevice.LANDevice.1.WiFi.Radio.2", "5GHz", True), False)
    _, params, body = fake.posts[0]
    assert params["y"].endswith("Radio.2") and params["x"].endswith("SetWifiCoverEnable")
    assert body == {"x.Enable": ["0"], "x.RadioInst": ["2"], "y.Enable": ["0"]}


async def test_login_fits_in_80x24(monkeypatch):
    monkeypatch.setattr(app_module.settings, "load", lambda: ("", "", ""))
    app = OntApp()
    async with app.run_test(size=(80, 24)) as pilot:
        await pilot.pause()
        assert app.screen.max_scroll_y == 0
        assert app.screen.query_one("#enter").region.bottom <= 24


async def test_ui_login_filter_and_block(monkeypatch):
    fake, saved = FakeRouter(), []
    monkeypatch.setattr(app_module.settings, "load", lambda: ("", "", ""))
    monkeypatch.setattr(app_module.settings, "save", lambda *a: saved.append(a) or True)
    app = OntApp()
    app.make_router = lambda host: Router(host, httpx.MockTransport(fake))
    async with app.run_test(size=(140, 40)) as pilot:
        await pilot.pause()
        assert isinstance(app.screen, LoginScreen)
        assert app.screen.query_one("#remember", Checkbox).value
        app.screen.query_one("#host", Input).value = "192.168.18.1"
        app.screen.query_one("#user", Input).value = "admin"
        app.screen.query_one("#password", Input).value = "errada"
        app.screen.query_one("#password").focus()
        await pilot.press("enter")
        await app.workers.wait_for_complete()
        await pilot.pause()
        assert isinstance(app.screen, LoginScreen) and not saved

        app.screen.query_one("#password", Input).value = "s&nh@#ç"
        await pilot.press("enter")
        await app.workers.wait_for_complete()
        await pilot.pause()
        await app.workers.wait_for_complete()
        assert isinstance(app.screen, MainScreen) and saved
        table = app.screen.query_one("#devices", DataTable)
        assert table.row_count == 2

        assert str(table.get_row_at(0)[3]) == "aa:bb:cc:00:00:01"
        assert table.get_row_at(0)[7] == "1h 2min"
        for key, tab in (("3", "tab-wifi"), ("2", "tab-wan")):
            await pilot.press(key)
            await pilot.pause()
            assert app.screen.query_one(TabbedContent).active == tab

        await pilot.press("slash", *"sala")
        await pilot.pause()
        assert app.screen.query_one(TabbedContent).active == "tab-devices"
        assert table.row_count == 1
        table.focus()
        await pilot.press("b")
        await pilot.pause()
        assert isinstance(app.screen, Confirm)
        await pilot.click("#yes")
        await app.workers.wait_for_complete()
        assert "aa:bb:cc:00:00:01" in fake.filter
    assert "logout" in fake.posts[-1][0]

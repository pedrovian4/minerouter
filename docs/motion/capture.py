"""Roda a TUI de verdade sobre um roteador fictício e salva cada tela em SVG."""

import asyncio
import json
from pathlib import Path

from textual.widgets import DataTable, Input

from ont_tui import app as ui
from ont_tui.client import Device, Radio, Ssid, Status, Wan

BUILD = Path(__file__).parent / "build"

DEVICES = [
    Device("5e:10:00:00:00:01", "notebook", "", "SSID5", True, "9:12", ["192.168.18.20"], -47, "1201/960"),
    Device("5e:10:00:00:00:02", "celular", "", "SSID5", True, "6:05", ["192.168.18.21"], -52, "864/720"),
    Device("5e:10:00:00:00:03", "tv-da-sala", "", "SSID1", True, "1:48", ["192.168.18.22"], -78, "26/13"),
    Device("5e:10:00:00:00:04", "camera-portao", "", "SSID1", True, "52:30", ["192.168.18.23"], -66, "65/58"),
    Device("5e:10:00:00:00:05", "ar-condicionado", "", "SSID1", True, "70:36", ["192.168.18.24"], -61, "72/65"),
    Device("5e:10:00:00:00:06", "videogame", "", "LAN2", True, "3:20", ["192.168.18.25"]),
    Device("5e:10:00:00:00:07", "impressora", "", "LAN3", True, "120:02", ["192.168.18.26"]),
    Device("5e:10:00:00:00:0f", "", "", "SSID1", True, "0:04", ["192.168.18.31"], -71, "39/26"),
    Device("5e:10:00:00:00:08", "tablet", "", "SSID5", False, "19:07", ["192.168.18.27"]),
    Device("5e:10:00:00:00:09", "caixa-de-som", "", "SSID1", False, "44:51", ["192.168.18.28"]),
]


class DemoRouter:
    base = "http://192.168.18.1"

    def __init__(self, host):
        pass

    async def login(self, user, password): ...

    async def close(self): ...

    async def devices(self):
        return DEVICES

    async def status(self):
        return Status("EG8145X6-10", "V5R023C00S178", 2_711_400, "8%", "57%", "ok", -19.4, 2.05, "40")

    async def wans(self):
        day = 86400 * 31 + 9 * 3600
        return [
            Wan("INTERNET", "Connected", "203.0.113.24", "203.0.113.1", "198.51.100.10", "200", "", day, "ERROR_NONE"),
            Wan("VOIP", "Connected", "10.20.0.8", "10.20.0.1", "10.20.0.53", "101", "", day, "ERROR_NONE"),
        ]

    async def wifi(self):
        d = "InternetGatewayDevice.LANDevice.1."
        return (
            [Radio(d + "WiFi.Radio.1", "2.4GHz", True), Radio(d + "WiFi.Radio.2", "5GHz", True)],
            [Ssid(d + "WLANConfiguration.1", "minha-casa", True, "WPAand11i"),
             Ssid(d + "WLANConfiguration.5", "minha-casa-5G", True, "WPAand11i")],
        )  # fmt: skip

    async def block(self, mac, name=""):
        next(d for d in DEVICES if d.mac == mac).blocked = True


async def demo_ping(ip):
    return "perda 40%, média 212 ms, pico 640 ms"


async def main():
    BUILD.mkdir(exist_ok=True)
    ui.settings.load = lambda: ("", "", "")
    ui.settings.save = lambda *a: True
    ui.default_gateway = lambda: "192.168.18.1"
    ui.ping = demo_ping
    app = ui.OntApp()
    app.make_router = DemoRouter
    shots = {}

    async with app.run_test(size=(112, 27), notifications=True) as pilot:

        async def shot(name):
            await pilot.pause(0.15)
            shots[name] = app.export_screenshot(title="ont-tui")

        async def typed(prefix, text):
            for i, c in enumerate(text):
                await pilot.press(c)
                await shot(f"{prefix}{i}")

        await pilot.pause()
        app.screen.query_one("#user", Input).focus()
        await shot("login")
        await typed("user", "admin")
        app.screen.query_one("#password", Input).focus()
        await typed("pass", "segredo1")
        await pilot.press("enter")
        await pilot.pause(0.4)
        await shot("devices")
        await pilot.press("slash")
        await shot("search")
        await typed("find", "tv")
        app.screen.query_one("#devices").focus()
        await pilot.press("p")
        await pilot.pause(0.3)
        await shot("ping")
        app.clear_notifications()
        app.screen.query_one("#search", Input).value = ""
        await pilot.pause(0.2)
        app.screen.query_one("#devices", DataTable).move_cursor(row=7)
        await shot("select")
        await pilot.press("b")
        await shot("confirm")
        app.screen.query_one("#yes").focus()
        await shot("confirm_yes")
        await pilot.press("enter")
        await pilot.pause(0.4)
        await shot("blocked")
        app.clear_notifications()
        await pilot.press("2")
        await shot("wan")
        await pilot.press("3")
        await shot("wifi")
    (BUILD / "shots.js").write_text("window.SHOTS = " + json.dumps(shots) + ";")
    print(len(shots), "telas")


asyncio.run(main())

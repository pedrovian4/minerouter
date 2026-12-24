import argparse

from textual import on, work
from textual.app import App, ComposeResult
from textual.binding import Binding
from textual.containers import Horizontal, Vertical
from textual.screen import ModalScreen, Screen
from textual.widgets import (
    Button, Checkbox, DataTable, Footer, Header, Input, Label, Static, TabbedContent, TabPane,
)  # fmt: skip
from rich.markup import escape
from rich.text import Text

from . import settings
from .client import Device, LoginError, Radio, Router, RouterError
from .net import default_gateway, ping

REFRESH_SECONDS = 30


def duration(seconds: int) -> str:
    days, rest = divmod(seconds, 86400)
    hours, rest = divmod(rest, 3600)
    return f"{days}d {hours}h {rest // 60}min" if days else f"{hours}h {rest // 60}min"


def connected_for(value: str) -> str:
    """O roteador informa "horas:minutos"."""
    hours, sep, minutes = value.partition(":")
    if not (sep and hours.isdigit() and minutes.isdigit()):
        return value
    return duration(int(hours) * 3600 + int(minutes) * 60)


def optic_health(rx: float | None) -> str:
    # Classe B+: sensibilidade de -27 dBm e saturação em -8 dBm.
    if rx is None:
        return "[dim]sem leitura[/]"
    if rx < -27 or rx > -8:
        return f"[red]{rx} dBm, fora da faixa[/]"
    if rx < -25:
        return f"[yellow]{rx} dBm, no limite[/]"
    return f"[green]{rx} dBm, bom[/]"


def signal(rssi: int | None) -> str:
    if rssi is None:
        return ""
    color = "green" if rssi >= -60 else "yellow" if rssi >= -70 else "red"
    return f"[{color}]{rssi} dBm[/]"


class LoginScreen(Screen):
    CSS = """
    LoginScreen { align: center middle; }
    #box { width: 56; height: auto; border: round $primary; padding: 0 2; }
    #error { color: $error; height: auto; }
    #enter { width: 100%; }
    """

    def compose(self) -> ComposeResult:
        host, user, password = settings.load()
        with Vertical(id="box"):
            yield Label("[b]Entrar no roteador[/]")
            yield Label("Endereço")
            yield Input(host or default_gateway(), id="host")
            yield Label("Usuário")
            yield Input(user, id="user")
            yield Label("Senha")
            yield Input(password, password=True, id="password")
            yield Checkbox("Lembrar neste computador", True, id="remember")
            yield Static(id="error")
            yield Button("Entrar", variant="primary", id="enter")

    def on_mount(self) -> None:
        user = self.query_one("#user", Input)
        password = self.query_one("#password", Input)
        (self.query_one("#enter") if password.value else password if user.value else user).focus()

    @on(Button.Pressed, "#enter")
    @on(Input.Submitted)
    def submit(self) -> None:
        # Com o botão travado já há um login em curso; repetir gastaria tentativas.
        if not self.query_one("#enter", Button).disabled:
            host, user, password = (
                self.query_one(f"#{i}", Input).value for i in ("host", "user", "password")
            )
            host, user = host.strip(), user.strip()
            if not (host and user and password):
                self.query_one("#error", Static).update("Preencha todos os campos.")
                return
            self.query_one("#enter", Button).disabled = True
            self.query_one("#error", Static).update("")
            self.connect(host, user, password)

    @work(exclusive=True)
    async def connect(self, host: str, user: str, password: str) -> None:
        router = None
        try:
            router = self.app.make_router(host)
            await router.login(user, password)
        except Exception as e:
            if router:
                await router.close()
            message = str(e) if isinstance(e, RouterError) else f"Endereço inválido: {host}"
            self.query_one("#error", Static).update(escape(message))
            self.query_one("#enter", Button).disabled = False
            if isinstance(e, LoginError):
                self.query_one("#password", Input).focus()
            return
        if self.query_one("#remember", Checkbox).value:
            if not settings.save(host, user, password):
                self.app.notify("Sem chaveiro no sistema: a senha não foi salva.", severity="warning")
        else:
            settings.forget(host, user)
        self.app.router = router
        self.app.switch_screen(MainScreen(router))


class Confirm(ModalScreen[bool]):
    CSS = """
    Confirm { align: center middle; }
    #dialog { width: 60; height: auto; border: round $warning; padding: 1 2; background: $surface; }
    #dialog Horizontal { height: auto; align-horizontal: right; margin-top: 1; }
    #dialog Button { margin-left: 2; }
    """
    BINDINGS = [Binding("escape", "dismiss(False)", "Cancelar")]

    def __init__(self, message: str, action: str):
        super().__init__()
        self.message, self.action = message, action

    def compose(self) -> ComposeResult:
        with Vertical(id="dialog"):
            yield Static(self.message, markup=False)
            with Horizontal():
                yield Button("Cancelar", id="no")
                yield Button(self.action, variant="error", id="yes")

    def on_button_pressed(self, event: Button.Pressed) -> None:
        self.dismiss(event.button.id == "yes")


class MainScreen(Screen):
    CSS = """
    #status, #hint { padding: 1 2; height: auto; }
    #hint { color: $text-muted; padding: 0 2; }
    #search { margin: 0 1; }
    DataTable { height: 1fr; }
    """
    BINDINGS = [
        Binding("1", "tab('devices')", "Dispositivos", show=False),
        Binding("2", "tab('wan')", "Conexão", show=False),
        Binding("3", "tab('wifi')", "Wi-Fi", show=False),
        Binding("r", "refresh", "Atualizar"),
        Binding("slash", "search", "Buscar"),
        Binding("p", "ping", "Ping"),
        Binding("b", "block", "Bloquear/liberar"),
        Binding("w", "radio", "Ligar/desligar rádio"),
        Binding("ctrl+r", "reboot", "Reiniciar roteador"),
        Binding("q", "app.quit", "Sair"),
    ]

    def __init__(self, router: Router):
        super().__init__()
        self.router = router
        self.devices: list[Device] = []
        self.radios: list[Radio] = []

    def compose(self) -> ComposeResult:
        yield Header()
        with TabbedContent():
            with TabPane("1 Dispositivos", id="tab-devices"):
                yield Input(placeholder="Filtrar por nome, IP ou MAC", id="search")
                yield DataTable(id="devices", cursor_type="row")
                yield Static(
                    "Aparelhos ligados a um repetidor aparecem na porta LAN dele, sem sinal.",
                    id="hint",
                )
            with TabPane("2 Conexão", id="tab-wan"):
                yield Static("Carregando...", id="status")
                yield DataTable(id="wans", cursor_type="row")
            with TabPane("3 Wi-Fi", id="tab-wifi"):
                yield DataTable(id="radios", cursor_type="row")
                yield DataTable(id="ssids", cursor_type="none")
        yield Footer()

    def on_mount(self) -> None:
        self.app.sub_title = self.router.base
        columns = {
            "devices": ("", "Nome", "IP", "MAC", "Porta", "Sinal", "Mbps env/rec", "Conectado há"),
            "wans": ("Conexão", "Estado", "IP", "Gateway", "DNS", "VLAN", "Ativa há", "Último erro"),
            "radios": ("Rádio", "Estado"),
            "ssids": ("Rede", "Instância", "Estado", "Segurança"),
        }
        for table, names in columns.items():
            self.query_one(f"#{table}", DataTable).add_columns(*names)
        self.query_one("#devices").focus()
        self.load()
        self.set_interval(REFRESH_SECONDS, self.load)

    @work(exclusive=True, group="load")
    async def load(self) -> None:
        # Blocos independentes: uma página que mudou de formato não derruba as outras.
        for step in (self.load_devices, self.load_status, self.load_wifi):
            try:
                await step()
            except LoginError as e:
                self.notify(str(e), severity="error", markup=False)
                return
            except (RouterError, KeyError) as e:
                self.notify(f"Falha ao atualizar: {e}", severity="error", markup=False)

    async def load_devices(self) -> None:
        self.devices = await self.router.devices()
        self.show_devices()

    async def load_status(self) -> None:
        s = await self.router.status()
        self.query_one("#status", Static).update(
            f"[b]{escape(s.model)}[/]  firmware {escape(s.firmware)}\n"
            f"Ligado há {duration(s.uptime)}   CPU {s.cpu}   Memória {s.memory}\n"
            f"Fibra: link {escape(s.optic_link)}, recepção {optic_health(s.rx_power)}, "
            f"transmissão {s.tx_power} dBm, {s.optic_temp} °C"
        )
        table = self.query_one("#wans", DataTable)
        rows = await self.router.wans()
        table.clear()
        for w in rows:
            color = "green" if w.status == "Connected" else "red"
            error = "" if w.error == "ERROR_NONE" else w.error
            table.add_row(
                Text(w.name), Text(w.status, color), w.ip, w.gateway, w.dns,
                w.vlan, duration(w.uptime), Text(error),
            )  # fmt: skip

    async def load_wifi(self) -> None:
        self.radios, ssids = await self.router.wifi()
        state = {True: "[green]ligado[/]", False: "[red]desligado[/]"}
        table = self.query_one("#radios", DataTable)
        row = table.cursor_row
        table.clear()
        for r in self.radios:
            table.add_row(r.band, state[r.enabled], key=r.domain)
        table.move_cursor(row=row)
        table = self.query_one("#ssids", DataTable)
        table.clear()
        for s in ssids:
            table.add_row(Text(s.name), "SSID" + s.domain.rsplit(".", 1)[-1], state[s.enabled], s.security)

    @on(Input.Changed, "#search")
    def show_devices(self) -> None:
        table = self.query_one("#devices", DataTable)
        selected = self.selected_device()
        term = self.query_one("#search", Input).value.strip().lower()
        table.clear()
        for d in self.devices:
            if term and term not in " ".join([d.name, d.kind, d.mac, *d.ips]).lower():
                continue
            mark = "[red]bloqueado[/]" if d.blocked else "[green]●[/]" if d.online else "[dim]○[/]"
            table.add_row(
                # Text evita que ":ab:" num MAC ou IPv6 vire emoji.
                mark, Text(d.name or d.kind or "sem nome"), Text(d.ipv4 or next(iter(d.ips), "")),
                Text(d.mac), d.port, signal(d.rssi), d.rate, connected_for(d.connected), key=d.mac,
            )  # fmt: skip
        if selected and selected.mac in table.rows:
            table.move_cursor(row=table.get_row_index(selected.mac))

    def selected_device(self) -> Device | None:
        table = self.query_one("#devices", DataTable)
        if not table.row_count:
            return None
        mac = table.coordinate_to_cell_key(table.cursor_coordinate).row_key.value
        return next((d for d in self.devices if d.mac == mac), None)

    def on_tab(self, tab: str) -> bool:
        if self.query_one(TabbedContent).active == tab:
            return True
        self.notify("Essa ação vale em outra aba.", severity="warning", markup=False)
        return False

    def action_tab(self, name: str) -> None:
        # Com o foco ainda na aba antiga, o TabbedContent volta para ela.
        self.set_focus(None)
        self.query_one(TabbedContent).active = f"tab-{name}"
        table = {"devices": "devices", "wan": "wans", "wifi": "radios"}[name]
        self.call_after_refresh(self.query_one(f"#{table}").focus)

    def action_refresh(self) -> None:
        self.load()

    def action_search(self) -> None:
        self.set_focus(None)
        self.query_one(TabbedContent).active = "tab-devices"
        self.call_after_refresh(self.query_one("#search").focus)

    @work(exclusive=True, group="ping")
    async def action_ping(self) -> None:
        if not self.on_tab("tab-devices") or not (d := self.selected_device()):
            return
        if not d.ipv4:
            self.notify("Este aparelho não tem IPv4.", severity="warning", markup=False)
            return
        self.notify(f"Testando {d.ipv4}...", markup=False)
        self.notify(f"{d.name or d.mac}: {await ping(d.ipv4)}", timeout=10, markup=False)

    @work(group="write")
    async def action_block(self) -> None:
        if not self.on_tab("tab-devices") or not (d := self.selected_device()):
            return
        name = d.name or d.mac
        verb = "Liberar" if d.blocked else "Bloquear"
        if not await self.app.push_screen_wait(Confirm(f"{verb} {name} ({d.mac})?", verb)):
            return
        job = self.router.unblock(d.mac) if d.blocked else self.router.block(d.mac, d.name)
        await self.run_write(job, f"{name}: {'liberado' if d.blocked else 'bloqueado'}.")

    @work(group="write")
    async def action_radio(self) -> None:
        table = self.query_one("#radios", DataTable)
        if not self.on_tab("tab-wifi") or not table.row_count:
            return
        radio = self.radios[table.cursor_row]
        verb = "Desligar" if radio.enabled else "Ligar"
        warning = "\nQuem estiver nessa rede cai, talvez este computador também." if radio.enabled else ""
        if await self.app.push_screen_wait(Confirm(f"{verb} o Wi-Fi {radio.band}?{warning}", verb)):
            await self.run_write(
                self.router.set_radio(radio, not radio.enabled), f"Comando enviado ao rádio {radio.band}."
            )

    @work(group="write")
    async def action_reboot(self) -> None:
        text = "Reiniciar o roteador? A internet da casa cai por alguns minutos."
        if await self.app.push_screen_wait(Confirm(text, "Reiniciar")):
            await self.run_write(self.router.reboot(), "Roteador reiniciando.", reload=False)

    async def run_write(self, job, success: str, reload: bool = True) -> None:
        try:
            await job
        except RouterError as e:
            self.notify(str(e), severity="error", markup=False)
        else:
            self.notify(success, markup=False)
        if reload:
            self.load()


class OntApp(App):
    TITLE = "ont-tui"
    ENABLE_COMMAND_PALETTE = False
    make_router = Router

    def __init__(self) -> None:
        super().__init__()
        self.router: Router | None = None

    def on_mount(self) -> None:
        self.push_screen(LoginScreen())

    async def on_unmount(self) -> None:
        if self.router:
            await self.router.close()


def main() -> None:
    parser = argparse.ArgumentParser(prog="ont-tui", description="Gerencia o roteador pelo terminal.")
    parser.add_argument("command", nargs="?", choices=["mcp"], help="mcp: inicia o servidor MCP (stdio)")
    if parser.parse_args().command == "mcp":
        from . import mcp_server

        mcp_server.main()
    else:
        OntApp().run()

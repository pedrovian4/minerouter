//! Conduz a TUI de verdade com um roteador fictício e salva cada tela em SVG.

use std::fmt::Write as _;
use std::path::Path;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use minerouter::app::{App, Effect, Msg, Severity, Write};
use minerouter::client::{Device, Radio, Ssid, Status, Wan};
use minerouter::settings::Login;
use minerouter::ui::snapshot;
use ratatui::buffer::Buffer;
use ratatui::layout::Position;
use ratatui::style::{Color, Modifier};

const SIZE: (u16, u16) = (112, 27);

fn devices() -> Vec<Device> {
    [
        ("01", "notebook", "SSID5", true, "9:12", "20", Some(-47), "1201/960"),
        ("02", "celular", "SSID5", true, "6:05", "21", Some(-52), "864/720"),
        ("03", "tv-da-sala", "SSID1", true, "1:48", "22", Some(-78), "26/13"),
        ("04", "camera-portao", "SSID1", true, "52:30", "23", Some(-66), "65/58"),
        ("05", "ar-condicionado", "SSID1", true, "70:36", "24", Some(-61), "72/65"),
        ("06", "videogame", "LAN2", true, "3:20", "25", None, ""),
        ("07", "impressora", "LAN3", true, "120:02", "26", None, ""),
        ("0f", "", "SSID1", true, "0:04", "31", Some(-71), "39/26"),
        ("08", "tablet", "SSID5", false, "19:07", "27", None, ""),
        ("09", "caixa-de-som", "SSID1", false, "44:51", "28", None, ""),
    ]
    .map(|(mac, name, port, online, connected, ip, rssi, rate)| Device {
        mac: format!("5e:10:00:00:00:{mac}"),
        name: name.into(),
        kind: String::new(),
        port: port.into(),
        online,
        connected: connected.into(),
        ips: vec![format!("192.168.18.{ip}")],
        rssi,
        rate: rate.into(),
        blocked: false,
    })
    .into()
}

fn wan(name: &str, ip: &str, gateway: &str, dns: &str, vlan: &str) -> Wan {
    Wan {
        name: name.into(),
        status: "Connected".into(),
        ip: ip.into(),
        gateway: gateway.into(),
        dns: dns.into(),
        vlan: vlan.into(),
        service: String::new(),
        uptime: 86400 * 31 + 9 * 3600,
        error: "ERROR_NONE".into(),
    }
}

/// O que o roteador fictício responde a cada pedido da TUI.
fn answer(app: &mut App, effect: Effect) {
    match effect {
        Effect::Login { login, .. } => {
            app.update(Msg::LoggedIn { base: format!("http://{}", login.host) });
            app.update(Msg::Devices(devices()));
            app.update(Msg::Status(Status {
                model: "EG8145X6-10".into(),
                firmware: "V5R023C00S178".into(),
                uptime: 2_711_400,
                cpu: "8%".into(),
                memory: "57%".into(),
                optic_link: "ok".into(),
                rx_power: Some(-19.4),
                tx_power: Some(2.05),
                optic_temp: "40".into(),
            }));
            app.update(Msg::Wans(vec![
                wan("INTERNET", "203.0.113.24", "203.0.113.1", "198.51.100.10", "200"),
                wan("VOIP", "10.20.0.8", "10.20.0.1", "10.20.0.53", "101"),
            ]));
            let radio = |i: u8, band: &str| Radio { domain: format!("Radio.{i}"), band: band.into(), enabled: true };
            let ssid = |i: u8, name: &str| Ssid {
                domain: format!("WLANConfiguration.{i}"),
                name: name.into(),
                enabled: true,
                security: "WPAand11i".into(),
            };
            app.update(Msg::Wifi(
                vec![radio(1, "2.4GHz"), radio(2, "5GHz")],
                vec![ssid(1, "minha-casa"), ssid(5, "minha-casa-5G")],
            ));
        }
        Effect::Ping { name, .. } => {
            app.notify(Severity::Info, format!("{name}: perda 40%, média 212 ms, pico 640 ms"));
        }
        Effect::Write(Write::Block { mac, .. }) => {
            let mut devices = devices();
            devices.iter_mut().filter(|d| d.mac == mac).for_each(|d| d.blocked = true);
            app.notify(Severity::Info, format!("{mac}: bloqueado."));
            app.update(Msg::Devices(devices));
        }
        other => unreachable!("fora do roteiro: {other:?}"),
    }
}

struct Script {
    app: App,
    shots: serde_json::Map<String, serde_json::Value>,
}

impl Script {
    fn shot(&mut self, name: &str) {
        let (buffer, cursor) = snapshot(&mut self.app, SIZE.0, SIZE.1);
        self.shots.insert(name.into(), svg(&buffer, cursor).into());
    }

    fn press(&mut self, code: KeyCode) {
        if let Some(effect) = self.app.key(KeyEvent::new(code, KeyModifiers::NONE)) {
            answer(&mut self.app, effect);
        }
    }

    fn typed(&mut self, prefix: &str, text: &str) {
        for (i, c) in text.chars().enumerate() {
            self.press(KeyCode::Char(c));
            self.shot(&format!("{prefix}{i}"));
        }
    }
}

pub fn run(build: &Path) -> anyhow::Result<()> {
    let app = App::new(Login { host: "192.168.18.1".into(), ..Login::default() });
    let mut s = Script { app, shots: Default::default() };
    s.shot("home");
    s.press(KeyCode::Enter);
    s.shot("login");
    s.typed("user", "admin");
    s.press(KeyCode::Tab);
    s.typed("pass", "segredo1");
    s.press(KeyCode::Enter);
    s.shot("devices");
    s.press(KeyCode::Char('/'));
    s.shot("search");
    s.typed("find", "tv");
    s.press(KeyCode::Enter);
    s.press(KeyCode::Char('p'));
    s.shot("ping");
    s.app.toasts.clear();
    s.press(KeyCode::Char('/'));
    s.press(KeyCode::Backspace);
    s.press(KeyCode::Backspace);
    s.press(KeyCode::Enter);
    s.press(KeyCode::Home);
    (0..7).for_each(|_| s.press(KeyCode::Down));
    s.shot("select");
    s.press(KeyCode::Char('b'));
    s.shot("confirm");
    s.press(KeyCode::Tab);
    s.shot("confirm_yes");
    s.press(KeyCode::Enter);
    s.shot("blocked");
    s.app.toasts.clear();
    s.press(KeyCode::Char('2'));
    s.shot("wan");
    s.press(KeyCode::Char('3'));
    s.shot("wifi");

    std::fs::create_dir_all(build)?;
    std::fs::write(build.join("shots.js"), format!("window.SHOTS = {};", serde_json::to_string(&s.shots)?))?;
    println!("{} telas", s.shots.len());
    Ok(())
}

const CELL: (f64, f64) = (12.2, 24.4);
const LEFT: f64 = 9.0;
const TOP: f64 = 41.0;

fn hex(color: Color) -> String {
    match color {
        Color::Rgb(r, g, b) => format!("#{r:02x}{g:02x}{b:02x}"),
        Color::White => "#ffffff".into(),
        other => unreachable!("a TUI só usa RGB e branco: {other:?}"),
    }
}

fn svg(buffer: &Buffer, cursor: Option<Position>) -> String {
    let (cols, rows) = (f64::from(buffer.area.width), f64::from(buffer.area.height));
    let (width, height) = (cols * CELL.0 + 2.0 * LEFT, rows * CELL.1 + TOP + LEFT);
    let mut out = format!(
        r##"<svg viewBox="0 0 {width:.1} {height:.1}" xmlns="http://www.w3.org/2000/svg"><rect x=".5" y=".5" width="{:.1}" height="{:.1}" rx="8" fill="#292929" stroke="#fff" stroke-opacity=".35"/><text x="{:.1}" y="27" fill="#c5c8c6" text-anchor="middle" font-family="arial" font-weight="700" font-size="18">minerouter</text><g transform="translate(26 22)"><circle r="7" fill="#ff5f57"/><circle cx="22" r="7" fill="#febc2e"/><circle cx="44" r="7" fill="#28c840"/></g><g font-family="Fira Code" font-size="20" style="font-variant-ligatures:none" shape-rendering="crispEdges">"##,
        width - 1.0,
        height - 1.0,
        width / 2.0
    );
    for y in 0..buffer.area.height {
        let mut x = 0;
        while x < buffer.area.width {
            let style = |x: u16| {
                let cell = &buffer[(x, y)];
                let swap = cell.modifier.contains(Modifier::REVERSED) ^ (cursor == Some(Position::new(x, y)));
                let (fg, bg) = if swap { (cell.bg, cell.fg) } else { (cell.fg, cell.bg) };
                (fg, bg, cell.modifier.contains(Modifier::BOLD))
            };
            let (fg, bg, bold) = style(x);
            let start = x;
            let mut text = String::new();
            while x < buffer.area.width && style(x) == (fg, bg, bold) {
                text.push_str(buffer[(x, y)].symbol());
                x += 1;
            }
            let (left, top) = (LEFT + f64::from(start) * CELL.0, TOP + f64::from(y) * CELL.1);
            let run = f64::from(x - start) * CELL.0;
            // A sobra de altura evita frestas entre as linhas quando o SVG é reduzido.
            let _ =
                write!(out, r#"<rect x="{left:.1}" y="{top:.1}" width="{run:.1}" height="25" fill="{}"/>"#, hex(bg));
            if !text.trim().is_empty() {
                // O navegador junta espaços comuns seguidos.
                let text = text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace(' ', "\u{a0}");
                let weight = if bold { 700 } else { 400 };
                let _ = write!(
                    out,
                    r#"<text x="{left:.1}" y="{:.1}" textLength="{run:.1}" fill="{}" font-weight="{weight}">{text}</text>"#,
                    top + 18.5,
                    hex(fg)
                );
            }
        }
    }
    out + "</g></svg>"
}

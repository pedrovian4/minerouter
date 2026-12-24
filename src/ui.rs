//! Desenho da TUI. Só lê o estado, exceto pela rolagem das tabelas e pelas áreas clicáveis.

use crossterm::event::{KeyCode, KeyModifiers};
use ratatui::Frame;
use ratatui::buffer::Buffer;
use ratatui::layout::{Alignment, Constraint, Layout, Position, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Clear, Paragraph};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use crate::app::{App, Confirm, Hit, Input, LoginFocus, LoginForm, Screen, Severity, Tab, TableView, Toast};
use crate::client::{Status, instance};

const BG: Color = Color::Rgb(18, 18, 18);
const SURFACE: Color = Color::Rgb(30, 30, 30);
const PANEL: Color = Color::Rgb(36, 47, 56);
const TEXT: Color = Color::Rgb(224, 224, 224);
const MUTED: Color = Color::Rgb(145, 145, 145);
const PRIMARY: Color = Color::Rgb(1, 120, 212);
const ACCENT: Color = Color::Rgb(255, 166, 43);
const GREEN: Color = Color::Rgb(78, 191, 113);
const YELLOW: Color = Color::Rgb(255, 190, 70);
const RED: Color = Color::Rgb(240, 95, 120);
const DANGER: Color = Color::Rgb(176, 48, 80);

const FOOTER: [(&str, &str, KeyCode, KeyModifiers); 7] = [
    ("r", "Atualizar", KeyCode::Char('r'), KeyModifiers::NONE),
    ("/", "Buscar", KeyCode::Char('/'), KeyModifiers::NONE),
    ("p", "Ping", KeyCode::Char('p'), KeyModifiers::NONE),
    ("b", "Bloquear/liberar", KeyCode::Char('b'), KeyModifiers::NONE),
    ("w", "Ligar/desligar rádio", KeyCode::Char('w'), KeyModifiers::NONE),
    ("^r", "Reiniciar roteador", KeyCode::Char('r'), KeyModifiers::CONTROL),
    ("q", "Sair", KeyCode::Char('q'), KeyModifiers::NONE),
];

const DISCOVER_FOOTER: [(&str, &str, KeyCode, KeyModifiers); 4] = [
    ("r", "Varredura", KeyCode::Char('r'), KeyModifiers::NONE),
    ("↑↓", "Navegar", KeyCode::Up, KeyModifiers::NONE),
    ("Esc", "Voltar", KeyCode::Esc, KeyModifiers::NONE),
    ("q", "Sair", KeyCode::Char('q'), KeyModifiers::NONE),
];

const TRAFFIC_FOOTER: [(&str, &str, KeyCode, KeyModifiers); 4] = [
    ("r", "Capturar", KeyCode::Char('r'), KeyModifiers::NONE),
    ("↑↓", "Navegar", KeyCode::Up, KeyModifiers::NONE),
    ("Esc", "Voltar", KeyCode::Esc, KeyModifiers::NONE),
    ("q", "Sair", KeyCode::Char('q'), KeyModifiers::NONE),
];

fn duration(seconds: u64) -> String {
    let (days, hours, minutes) = (seconds / 86400, seconds % 86400 / 3600, seconds % 3600 / 60);
    if days > 0 { format!("{days}d {hours}h {minutes}min") } else { format!("{hours}h {minutes}min") }
}

/// O roteador informa "horas:minutos".
fn connected_for(value: &str) -> String {
    let parsed = value.split_once(':').and_then(|(h, m)| Some((h.parse::<u32>().ok()?, m.parse::<u32>().ok()?)));
    parsed.map_or_else(|| value.to_string(), |(h, m)| duration(u64::from(h) * 3600 + u64::from(m) * 60))
}

fn optic_health(rx: Option<f64>) -> Span<'static> {
    // Classe B+: sensibilidade de -27 dBm e saturação em -8 dBm.
    match rx {
        None => Span::styled("sem leitura", MUTED),
        Some(rx) if !(-27.0..=-8.0).contains(&rx) => Span::styled(format!("{rx:?} dBm, fora da faixa"), RED),
        Some(rx) if rx < -25.0 => Span::styled(format!("{rx:?} dBm, no limite"), YELLOW),
        Some(rx) => Span::styled(format!("{rx:?} dBm, bom"), GREEN),
    }
}

fn signal(rssi: Option<i32>) -> Span<'static> {
    match rssi {
        None => Span::raw(""),
        Some(rssi) => {
            let color = if rssi >= -60 {
                GREEN
            } else if rssi >= -70 {
                YELLOW
            } else {
                RED
            };
            Span::styled(format!("{rssi} dBm"), color)
        }
    }
}

fn on_off(enabled: bool) -> Span<'static> {
    if enabled { Span::styled("ligado", GREEN) } else { Span::styled("desligado", RED) }
}

pub fn draw(app: &mut App, frame: &mut Frame) {
    app.hits.clear();
    let area = frame.area();
    frame.buffer_mut().set_style(area, Style::new().fg(TEXT).bg(BG));
    match app.screen {
        Screen::Home => draw_home(app, frame),
        Screen::Router => {
            if let Some(form) = &app.login {
                draw_login(form, &mut app.hits, frame);
            } else {
                draw_main(app, frame);
            }
        }
        Screen::Discover => draw_discover(app, frame),
        Screen::Traffic => draw_traffic(app, frame),
        Screen::Offensive => draw_offensive(app, frame),
    }
    if let Some(confirm) = &app.confirm {
        dim(frame.buffer_mut());
        app.hits.clear();
        draw_confirm(confirm, &mut app.hits, frame);
    }
    draw_toasts(&app.toasts, frame);
}

fn centered(area: Rect, width: u16, height: u16) -> Rect {
    let (width, height) = (width.min(area.width), height.min(area.height));
    Rect::new(area.x + (area.width - width) / 2, area.y + (area.height - height) / 2, width, height)
}

fn rounded(color: Color) -> Block<'static> {
    Block::bordered().border_type(BorderType::Rounded).border_style(color)
}

/// Encurta para caber, mantendo o cursor visível.
fn draw_input(input: &Input, mask: bool, placeholder: &str, focused: bool, area: Rect, frame: &mut Frame) {
    let border = if focused { PRIMARY } else { SURFACE };
    let block = rounded(border).style(Style::new().bg(SURFACE));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let inner = Rect { x: inner.x + 1, width: inner.width.saturating_sub(2), ..inner };
    if input.value.is_empty() {
        frame.render_widget(Line::styled(placeholder, MUTED), inner);
    }
    let shown: Vec<char> = input.value.chars().map(|c| if mask { '•' } else { c }).collect();
    let width = |chars: &[char]| chars.iter().filter_map(|c| c.width()).sum::<usize>();
    let mut start = 0;
    while width(&shown[start..input.cursor]) >= usize::from(inner.width.max(1)) {
        start += 1;
    }
    if !shown.is_empty() {
        frame.render_widget(Line::raw(shown[start..].iter().collect::<String>()), inner);
    }
    if focused && inner.width > 0 && inner.height > 0 {
        let x = inner.x + width(&shown[start..input.cursor]) as u16;
        frame.set_cursor_position(Position::new(x, inner.y));
    }
}

fn draw_button(label: &str, color: Color, focused: bool, area: Rect, frame: &mut Frame) {
    let mut text = Style::new().fg(Color::White).add_modifier(Modifier::BOLD);
    if focused {
        text = text.add_modifier(Modifier::REVERSED);
    }
    let block = Block::new().style(Style::new().bg(color));
    frame.render_widget(block, area);
    let line = Line::from(Span::styled(format!(" {label} "), text)).alignment(Alignment::Center);
    frame.render_widget(line, Rect { y: area.y + area.height / 2, height: area.height.min(1), ..area });
}

fn draw_login(form: &LoginForm, hits: &mut Vec<(Rect, Hit)>, frame: &mut Frame) {
    let error = wrap(&form.error, 50);
    let area = centered(frame.area(), 56, 19 + error.len().max(1) as u16);
    let block = rounded(PRIMARY);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let inner = Rect { x: inner.x + 2, width: inner.width.saturating_sub(4), ..inner };
    let heights = [1, 1, 3, 1, 3, 1, 3, 1, error.len().max(1) as u16, 3];
    let [title, l1, host, l2, user, l3, password, remember, message, enter] =
        Layout::vertical(heights.map(Constraint::Length)).areas(inner);

    let bold = Style::new().add_modifier(Modifier::BOLD);
    frame.render_widget(Line::styled("Entrar no roteador", bold), title);
    for (area, text) in [(l1, "Endereço"), (l2, "Usuário"), (l3, "Senha")] {
        frame.render_widget(Line::raw(text), area);
    }
    for (area, focus, input) in [
        (host, LoginFocus::Host, &form.host),
        (user, LoginFocus::User, &form.user),
        (password, LoginFocus::Password, &form.password),
    ] {
        draw_input(input, focus == LoginFocus::Password, "", form.focus == focus, area, frame);
        hits.push((area, Hit::Field(focus)));
    }

    let mark = if form.remember { "[x]" } else { "[ ]" };
    let focused = form.focus == LoginFocus::Remember;
    let style = if focused { Style::new().bg(PRIMARY) } else { Style::new() };
    let line = Line::from(vec![Span::styled(mark, style.fg(GREEN)), Span::styled(" Lembrar neste computador", style)]);
    frame.render_widget(line, remember);
    hits.push((remember, Hit::Field(LoginFocus::Remember)));

    let error: Vec<Line> = error.into_iter().map(|l| Line::styled(l, RED)).collect();
    frame.render_widget(Paragraph::new(error), message);

    let (label, color) = if form.busy { ("Entrando...", PANEL) } else { ("Entrar", PRIMARY) };
    draw_button(label, color, form.focus == LoginFocus::Enter && !form.busy, enter, frame);
    hits.push((enter, Hit::Field(LoginFocus::Enter)));
}

fn draw_home(app: &mut App, frame: &mut Frame) {
    let items = Screen::ALL.len() as u16;
    let area = centered(frame.area(), 64, items + 7);
    let block = rounded(PRIMARY);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let inner = Rect { x: inner.x + 2, width: inner.width.saturating_sub(4), ..inner };

    let mut heights: Vec<Constraint> = vec![Constraint::Length(1), Constraint::Length(1)];
    heights.extend((0..Screen::ALL.len()).map(|_| Constraint::Length(1)));
    heights.extend([Constraint::Length(1), Constraint::Length(1)]);
    let areas = Layout::vertical(heights).split(inner);
    let (title, network) = (areas[0], areas[1]);
    let hint = areas[areas.len() - 1];

    let bold = Style::new().add_modifier(Modifier::BOLD);
    frame.render_widget(Line::styled("minerouter", bold), title);
    let gateway = if app.gateway().is_empty() { String::new() } else { format!(" · gateway {}", app.gateway()) };
    frame.render_widget(Line::styled(format!("rede local{gateway}"), MUTED), network);

    for (i, (_, name, desc, available)) in Screen::ALL.iter().enumerate() {
        let selected = i == app.home_selected;
        let marker = Span::styled(if selected { "▸ " } else { "  " }, Style::new().fg(if selected { PRIMARY } else { MUTED }));
        let number = Span::styled(format!("{}. ", i + 1), bold);
        let name = Span::styled(*name, bold);
        let desc = Span::styled(format!("  {desc}"), MUTED);
        let mut spans = vec![marker, number, name, desc];
        if !available {
            spans.push(Span::styled("  (em breve)", MUTED));
        }
        let area = areas[2 + i];
        if selected {
            frame.buffer_mut().set_style(area, Style::new().bg(PANEL));
        }
        frame.render_widget(Line::from(spans), area);
        app.hits.push((area, Hit::HomeItem(i)));
    }

    frame.render_widget(Line::styled("↑↓ seleciona · Enter abre · 1..4 direto · q sai", MUTED), hint);
}

fn draw_main(app: &mut App, frame: &mut Frame) {
    let [header, tabs, body, footer] =
        Layout::vertical([Constraint::Length(1), Constraint::Length(2), Constraint::Fill(1), Constraint::Length(1)])
            .areas(frame.area());

    let title = Line::from(vec![Span::raw("minerouter"), Span::styled(format!(" — {}", app.base), MUTED)]);
    frame.render_widget(Block::new().style(Style::new().bg(PANEL)), header);
    frame.render_widget(title.alignment(Alignment::Center), header);
    draw_tabs(app.tab, tabs, &mut app.hits, frame);
    match app.tab {
        Tab::Devices => draw_devices(app, body, frame),
        Tab::Wan => draw_wan(app, body, frame),
        Tab::Wifi => draw_wifi(app, body, frame),
    }
    draw_footer(&FOOTER, footer, &mut app.hits, frame);
}

fn draw_discover(app: &mut App, frame: &mut Frame) {
    let [header, body, footer] =
        Layout::vertical([Constraint::Length(1), Constraint::Fill(1), Constraint::Length(1)]).areas(frame.area());

    let title = Line::from(vec![Span::raw("minerouter"), Span::styled(" — descoberta", MUTED)]);
    frame.render_widget(Block::new().style(Style::new().bg(PANEL)), header);
    frame.render_widget(title.alignment(Alignment::Center), header);

    let [hint, table] = Layout::vertical([Constraint::Length(1), Constraint::Fill(1)]).areas(body);
    let status = if app.discovering { "Varrendo a rede..." } else { " " };
    frame.render_widget(Line::styled(status, MUTED), hint);

    let rows = app
        .hosts
        .iter()
        .map(|h| vec![Span::raw(h.ip.clone()), Span::raw(h.mac.clone().unwrap_or_default()), Span::raw(h.vendor.clone().unwrap_or_default())])
        .collect();
    draw_table(&["IP", "MAC", "Fabricante"], rows, 1, Some(&mut app.hosts_view), table, &mut app.hits, frame);

    draw_footer(&DISCOVER_FOOTER, footer, &mut app.hits, frame);
}

fn draw_traffic(app: &mut App, frame: &mut Frame) {
    let [header, body, footer] =
        Layout::vertical([Constraint::Length(1), Constraint::Fill(1), Constraint::Length(1)]).areas(frame.area());

    let title = Line::from(vec![Span::raw("minerouter"), Span::styled(" — tráfego", MUTED)]);
    frame.render_widget(Block::new().style(Style::new().bg(PANEL)), header);
    frame.render_widget(title.alignment(Alignment::Center), header);

    let [hint, table] = Layout::vertical([Constraint::Length(1), Constraint::Fill(1)]).areas(body);
    let status = if app.capturing { "Capturando..." } else { " " };
    frame.render_widget(Line::styled(status, MUTED), hint);

    let rows = app
        .flows
        .iter()
        .map(|f| {
            vec![
                Span::raw(f.mac.clone()),
                Span::raw(f.ip.clone()),
                Span::raw(format!("{} B", f.bytes)),
                Span::raw(f.packets.to_string()),
            ]
        })
        .collect();
    draw_table(&["MAC", "IP", "Bytes", "Pacotes"], rows, 1, Some(&mut app.flows_view), table, &mut app.hits, frame);

    draw_footer(&TRAFFIC_FOOTER, footer, &mut app.hits, frame);
}

fn draw_offensive(app: &mut App, frame: &mut Frame) {
    let [header, body, footer] =
        Layout::vertical([Constraint::Length(1), Constraint::Fill(1), Constraint::Length(1)]).areas(frame.area());

    let title = Line::from(vec![Span::raw("minerouter"), Span::styled(" — ofensivo", MUTED)]);
    frame.render_widget(Block::new().style(Style::new().bg(PANEL)), header);
    frame.render_widget(title.alignment(Alignment::Center), header);

    let [hint, table] = Layout::vertical([Constraint::Length(1), Constraint::Fill(1)]).areas(body);
    let status = if app.discovering {
        "Varrendo a rede..."
    } else {
        "Alvos na rede. Ações (arp_spoof, deauth) saem pelo MCP e exigem root."
    };
    frame.render_widget(Line::styled(status, MUTED), hint);

    let rows = app
        .hosts
        .iter()
        .map(|h| vec![Span::raw(h.ip.clone()), Span::raw(h.mac.clone().unwrap_or_default()), Span::raw(h.vendor.clone().unwrap_or_default())])
        .collect();
    draw_table(&["IP", "MAC", "Fabricante"], rows, 1, Some(&mut app.hosts_view), table, &mut app.hits, frame);

    draw_footer(&DISCOVER_FOOTER, footer, &mut app.hits, frame);
}

fn draw_tabs(active: Tab, area: Rect, hits: &mut Vec<(Rect, Hit)>, frame: &mut Frame) {
    let line = Rect { y: area.y + 1, height: area.height.saturating_sub(1), ..area };
    frame.render_widget(Line::styled("━".repeat(area.width.into()), Color::Rgb(45, 45, 45)), line);
    let mut x = area.x + 1;
    for (tab, label) in Tab::ALL {
        let cell = Rect::new(x, area.y, label.width() as u16, area.height).intersection(area);
        let style = if tab == active { Style::new().add_modifier(Modifier::BOLD) } else { Style::new().fg(MUTED) };
        let mut lines = vec![Line::styled(label, style)];
        if tab == active {
            lines.push(Line::styled("━".repeat(cell.width.into()), PRIMARY));
        }
        frame.render_widget(Paragraph::new(lines), cell);
        hits.push((cell, Hit::Tab(tab)));
        x += label.width() as u16 + 2;
    }
}

fn draw_footer(items: &[(&str, &str, KeyCode, KeyModifiers)], area: Rect, hits: &mut Vec<(Rect, Hit)>, frame: &mut Frame) {
    frame.render_widget(Block::new().style(Style::new().bg(PANEL)), area);
    let mut x = area.x + 1;
    for &(key, label, code, modifiers) in items {
        let width = (key.width() + 1 + label.width()) as u16;
        let cell = Rect::new(x, area.y, width, 1).intersection(area);
        let bold = Style::new().fg(ACCENT).add_modifier(Modifier::BOLD);
        frame.render_widget(Line::from(vec![Span::styled(key, bold), Span::raw(format!(" {label}"))]), cell);
        hits.push((cell, Hit::Key(code, modifiers)));
        x += width + 2;
    }
}

fn draw_devices(app: &mut App, area: Rect, frame: &mut Frame) {
    let [search, table, hint] =
        Layout::vertical([Constraint::Length(3), Constraint::Fill(1), Constraint::Length(1)]).areas(area);
    let search = Rect { x: search.x + 1, width: search.width.saturating_sub(2), ..search };
    let typing = app.searching && app.confirm.is_none();
    draw_input(&app.search, false, "Filtrar por nome, IP ou MAC", typing, search, frame);
    app.hits.push((search, Hit::Search));

    let rows = app
        .visible_devices()
        .into_iter()
        .map(|d| {
            let mark = if d.blocked {
                Span::styled("bloqueado", RED)
            } else if d.online {
                Span::styled("●", GREEN)
            } else {
                Span::styled("○", MUTED)
            };
            let name = [&d.name, &d.kind].into_iter().find(|n| !n.is_empty()).map_or("sem nome", |n| n);
            let ip = d.ipv4().or(d.ips.first().map(String::as_str)).unwrap_or_default();
            vec![
                mark,
                Span::raw(name.to_string()),
                Span::raw(ip.to_string()),
                Span::raw(d.mac.clone()),
                Span::raw(d.vendor().unwrap_or_default()),
                Span::raw(d.port.clone()),
                signal(d.rssi),
                Span::raw(d.rate.clone()),
                Span::raw(connected_for(&d.connected)),
            ]
        })
        .collect();
    let headers = ["", "Nome", "IP", "MAC", "Fabricante", "Porta", "Sinal", "Mbps env/rec", "Conectado há"];
    draw_table(&headers, rows, 2, Some(&mut app.devices_view), table, &mut app.hits, frame);
    let text = "  Aparelhos ligados a um repetidor aparecem na porta LAN dele, sem sinal.";
    frame.render_widget(Line::styled(text, MUTED), hint);
}

fn status_lines(s: &Status) -> Vec<Line<'static>> {
    let tx = s.tx_power.map_or("?".into(), |tx| format!("{tx:?}"));
    vec![
        Line::from(vec![
            Span::styled(s.model.clone(), Style::new().add_modifier(Modifier::BOLD)),
            Span::raw(format!("  firmware {}", s.firmware)),
        ]),
        Line::raw(format!("Ligado há {}   CPU {}   Memória {}", duration(s.uptime), s.cpu, s.memory)),
        Line::from(vec![
            Span::raw(format!("Fibra: link {}, recepção ", s.optic_link)),
            optic_health(s.rx_power),
            Span::raw(format!(", transmissão {tx} dBm, {} °C", s.optic_temp)),
        ]),
    ]
}

fn draw_wan(app: &mut App, area: Rect, frame: &mut Frame) {
    let [status, table] = Layout::vertical([Constraint::Length(5), Constraint::Fill(1)]).areas(area);
    let status = Rect {
        x: status.x + 2,
        y: status.y + 1,
        width: status.width.saturating_sub(4),
        height: status.height.saturating_sub(2),
    };
    let lines = app.status.as_ref().map_or_else(|| vec![Line::raw("Carregando...")], status_lines);
    frame.render_widget(Paragraph::new(lines), status);
    let rows = app
        .wans
        .iter()
        .map(|w| {
            let color = if w.status == "Connected" { GREEN } else { RED };
            let error = if w.error == "ERROR_NONE" { String::new() } else { w.error.clone() };
            vec![
                Span::raw(w.name.clone()),
                Span::styled(w.status.clone(), color),
                Span::raw(w.ip.clone()),
                Span::raw(w.gateway.clone()),
                Span::raw(w.dns.clone()),
                Span::raw(w.vlan.clone()),
                Span::raw(duration(w.uptime)),
                Span::raw(error),
            ]
        })
        .collect();
    let headers = ["Conexão", "Estado", "IP", "Gateway", "DNS", "VLAN", "Ativa há", "Último erro"];
    draw_table(&headers, rows, 1, Some(&mut app.wans_view), table, &mut app.hits, frame);
}

fn draw_wifi(app: &mut App, area: Rect, frame: &mut Frame) {
    let radios_height = app.radios.len().max(1) as u16 + 2;
    let [radios, ssids] = Layout::vertical([Constraint::Length(radios_height), Constraint::Fill(1)]).areas(area);
    let rows = app.radios.iter().map(|r| vec![Span::raw(r.band.clone()), on_off(r.enabled)]).collect();
    draw_table(&["Rádio", "Estado"], rows, 1, Some(&mut app.radios_view), radios, &mut app.hits, frame);
    let rows = app
        .ssids
        .iter()
        .map(|s| {
            vec![
                Span::raw(s.name.clone()),
                Span::raw(format!("SSID{}", instance(&s.domain))),
                on_off(s.enabled),
                Span::raw(s.security.clone()),
            ]
        })
        .collect();
    draw_table(&["Rede", "Instância", "Estado", "Segurança"], rows, 1, None, ssids, &mut app.hits, frame);
}

/// `pinned` colunas ficam fixas enquanto as demais rolam. Sem `view`, a tabela não tem cursor.
fn draw_table(
    headers: &[&str],
    rows: Vec<Vec<Span<'static>>>,
    pinned: usize,
    view: Option<&mut TableView>,
    area: Rect,
    hits: &mut Vec<(Rect, Hit)>,
    frame: &mut Frame,
) {
    const GAP: usize = 2;
    let widths: Vec<usize> = headers
        .iter()
        .enumerate()
        .map(|(i, h)| rows.iter().map(|r| r[i].width()).chain([h.width()]).max().unwrap_or(0))
        .collect();
    let visible = |skip: usize| (0..headers.len()).filter(move |i| *i < pinned || *i >= pinned + skip);
    let fits = |skip: usize| visible(skip).map(|i| widths[i] + GAP).sum::<usize>() < usize::from(area.width) + GAP;
    let height = usize::from(area.height.saturating_sub(1));
    let (mut skip, mut top, mut selected) = (0, 0, None);
    if let Some(view) = view {
        let needed = (0..headers.len() - pinned).find(|s| fits(*s)).unwrap_or(headers.len() - pinned - 1);
        view.skip = view.skip.min(needed);
        view.page = height;
        view.top = view.top.min(view.selected).max((view.selected + 1).saturating_sub(height.max(1)));
        view.top = view.top.min(rows.len().saturating_sub(height));
        (skip, top, selected) = (view.skip, view.top, Some(view.selected));
    }

    let line = |cells: Vec<Span<'static>>| {
        let mut spans = vec![Span::raw(" ")];
        for i in visible(skip) {
            let padding = widths[i] - cells[i].width() + GAP;
            spans.push(cells[i].clone());
            spans.push(Span::raw(" ".repeat(padding)));
        }
        Line::from(spans)
    };
    let row_area = |i: usize| Rect::new(area.x, area.y + i as u16, area.width, 1).intersection(area);

    let bold = Style::new().add_modifier(Modifier::BOLD);
    frame.buffer_mut().set_style(area, Style::new().bg(SURFACE));
    frame.buffer_mut().set_style(row_area(0), Style::new().bg(PANEL));
    frame.render_widget(line(headers.iter().map(|h| Span::styled(h.to_string(), bold)).collect()), row_area(0));
    // Avisa que as setas revelam mais colunas.
    if !fits(skip) && area.width > 0 && area.height > 0 {
        frame.buffer_mut().set_string(area.right() - 1, area.y, "›", bold.fg(ACCENT));
    }
    for (i, cells) in rows.into_iter().enumerate().skip(top).take(height) {
        let area = row_area(i - top + 1);
        frame.render_widget(line(cells), area);
        if let Some(selected) = selected {
            hits.push((area, Hit::Row(i)));
            if selected == i {
                frame.buffer_mut().set_style(area, bold.fg(Color::White).bg(PRIMARY));
            }
        }
    }
}

fn draw_confirm(confirm: &Confirm, hits: &mut Vec<(Rect, Hit)>, frame: &mut Frame) {
    let screen = frame.area();
    let width = 60.min(screen.width);
    let lines = wrap(&confirm.message, usize::from(width.saturating_sub(6)));
    let area = centered(screen, width, lines.len() as u16 + 8);
    frame.render_widget(Clear, area);
    let block = rounded(ACCENT).style(Style::new().fg(TEXT).bg(SURFACE));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let inner = Rect {
        x: inner.x + 2,
        y: inner.y + 1,
        width: inner.width.saturating_sub(4),
        height: inner.height.saturating_sub(2),
    };
    let [message, _, buttons] =
        Layout::vertical([Constraint::Fill(1), Constraint::Length(1), Constraint::Length(3)]).areas(inner);
    frame.render_widget(Paragraph::new(lines.into_iter().map(Line::raw).collect::<Vec<_>>()), message);
    let [_, no, _, yes] = Layout::horizontal([
        Constraint::Fill(1),
        Constraint::Length(16),
        Constraint::Length(2),
        Constraint::Length(16),
    ])
    .areas(buttons);
    draw_button("Cancelar", Color::Rgb(55, 55, 55), !confirm.yes, no, frame);
    draw_button(confirm.action, DANGER, confirm.yes, yes, frame);
    hits.extend([(no, Hit::Confirm(false)), (yes, Hit::Confirm(true))]);
}

fn draw_toasts(toasts: &[Toast], frame: &mut Frame) {
    let screen = frame.area();
    let width = 58.min(screen.width.saturating_sub(2));
    let mut bottom = screen.bottom().saturating_sub(2);
    for toast in toasts.iter().rev() {
        let lines = wrap(&toast.text, usize::from(width.saturating_sub(4)));
        let height = lines.len() as u16 + 2;
        if bottom < screen.y + height {
            break;
        }
        let area = Rect::new(screen.right() - width - 1, bottom - height, width, height);
        let color = match toast.severity {
            Severity::Info => GREEN,
            Severity::Warning => ACCENT,
            Severity::Error => RED,
        };
        frame.render_widget(Clear, area);
        frame.render_widget(Block::new().style(Style::new().fg(TEXT).bg(PANEL)), area);
        frame.render_widget(Paragraph::new(vec![Line::styled("▌", color); height.into()]), area);
        let inner = Rect::new(area.x + 2, area.y + 1, width.saturating_sub(4), height - 2);
        frame.render_widget(Paragraph::new(lines.into_iter().map(Line::raw).collect::<Vec<_>>()), inner);
        bottom = area.y.saturating_sub(1);
    }
}

fn dim(buffer: &mut Buffer) {
    let fade = |color: Color| match color {
        Color::Rgb(r, g, b) => Color::Rgb(r / 5 * 2, g / 5 * 2, b / 5 * 2),
        Color::White => Color::Rgb(100, 100, 100),
        other => other,
    };
    for cell in &mut buffer.content {
        cell.fg = fade(cell.fg);
        cell.bg = fade(cell.bg);
    }
}

/// Quebra por palavras; as maiores que a linha são partidas.
fn wrap(text: &str, width: usize) -> Vec<String> {
    let width = width.max(1);
    let mut lines = Vec::new();
    for paragraph in text.lines() {
        let mut line = String::new();
        for word in paragraph.split_whitespace() {
            if !line.is_empty() && line.width() + 1 + word.width() > width {
                lines.push(std::mem::take(&mut line));
            }
            if !line.is_empty() {
                line.push(' ');
            }
            for c in word.chars() {
                if !line.is_empty() && line.width() + c.width().unwrap_or(0) > width {
                    lines.push(std::mem::take(&mut line));
                }
                line.push(c);
            }
        }
        lines.push(line);
    }
    lines
}

/// Desenha fora de um terminal, para testes e para os GIFs do README.
pub fn snapshot(app: &mut App, width: u16, height: u16) -> (Buffer, Option<Position>) {
    use ratatui::{Terminal, backend::TestBackend};
    let mut terminal = Terminal::new(TestBackend::new(width, height)).expect("o TestBackend não falha");
    let mut cursor = None;
    let frame =
        terminal.draw(|frame| draw(app, frame)).map(|done| done.buffer.clone()).expect("o TestBackend não falha");
    if terminal.backend().cursor_visible() {
        cursor = Some(terminal.backend().cursor_position());
    }
    (frame, cursor)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn durations() {
        assert_eq!(connected_for("1:02"), "1h 2min");
        assert_eq!(connected_for("52:30"), "2d 4h 30min");
        assert_eq!(connected_for("--"), "--");
    }

    #[test]
    fn optic_thresholds() {
        assert!(optic_health(Some(-19.4)).content.contains("-19.4 dBm, bom"));
        assert!(optic_health(Some(-26.0)).content.contains("-26.0 dBm, no limite"));
        assert!(optic_health(Some(-27.5)).content.contains("fora da faixa"));
        assert!(optic_health(Some(-5.0)).content.contains("fora da faixa"));
        assert_eq!(optic_health(None).content, "sem leitura");
    }

    #[test]
    fn wraps_words_and_splits_long_ones() {
        assert_eq!(wrap("um dois três", 7), ["um dois", "três"]);
        assert_eq!(wrap("a\nabcdef", 4), ["a", "abcd", "ef"]);
        assert!(wrap("", 4).is_empty());
    }
}

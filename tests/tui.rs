mod common;

use std::sync::Arc;
use std::time::Duration;

use common::{FakeRouter, MemoryStore, PASSWORD, TV};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use minerouter::app::{App, Effect, Hit, Input, LoginFocus, Msg, Screen, Tab, Write};
use minerouter::client::{Device, Radio};
use minerouter::runner::{Event, Runner};
use minerouter::settings::Login;
use minerouter::ui::snapshot;
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};

fn press(app: &mut App, code: KeyCode) -> Option<Effect> {
    app.key(KeyEvent::new(code, KeyModifiers::NONE))
}

fn typed(app: &mut App, text: &str) {
    for c in text.chars() {
        assert_eq!(press(app, KeyCode::Char(c)), None);
    }
}

fn screen(app: &mut App, width: u16, height: u16) -> String {
    let (buffer, _) = snapshot(app, width, height);
    let rows = buffer.content.chunks(width.into());
    rows.map(|row| row.iter().map(|c| c.symbol()).collect::<String>() + "\n").collect()
}

fn device(mac: &str, name: &str) -> Device {
    Device { mac: mac.into(), name: name.into(), online: true, ips: vec!["10.0.0.2".into()], ..Device::default() }
}

fn main_screen(devices: Vec<Device>) -> App {
    let mut app = App::new(Login::default());
    app.open_tool(Screen::Router);
    app.update(Msg::LoggedIn { base: "http://192.168.18.1".into() });
    app.update(Msg::Devices(devices));
    app
}

struct Session {
    app: App,
    runner: Runner,
    rx: UnboundedReceiver<Event>,
}

impl Session {
    async fn until(&mut self, done: impl Fn(&App) -> bool) {
        while !done(&self.app) {
            let event = tokio::time::timeout(Duration::from_secs(10), self.rx.recv()).await;
            self.runner.event(event.expect("a TUI não chegou ao estado esperado").unwrap(), &mut self.app);
        }
    }

    fn press(&mut self, code: KeyCode) {
        if let Some(effect) = press(&mut self.app, code) {
            self.runner.run(effect);
        }
    }
}

#[tokio::test]
async fn login_filter_and_block() {
    let fake = FakeRouter::start().await;
    let store = Arc::new(MemoryStore::default());
    let (tx, rx) = unbounded_channel();
    let app = App::new(Login { host: fake.host.clone(), ..Login::default() });
    let mut s = Session { app, runner: Runner::new(store.clone(), tx), rx };

    s.app.open_tool(Screen::Router);
    typed(&mut s.app, "admin");
    s.press(KeyCode::Tab);
    typed(&mut s.app, "errada");
    s.press(KeyCode::Enter);
    // Um segundo Enter durante o login não pode gastar outra tentativa.
    s.press(KeyCode::Enter);
    s.until(|app| app.login.as_ref().is_some_and(|f| !f.error.is_empty())).await;
    assert_eq!(fake.state().logins, 1);
    assert_eq!(store.0.lock().unwrap().user, "");

    s.app.login.as_mut().unwrap().password = Input::new("");
    s.app.paste(PASSWORD);
    s.press(KeyCode::Enter);
    s.until(|app| app.devices.len() == 2 && !app.radios.is_empty()).await;
    assert!(s.app.login.is_none());
    let shown = screen(&mut s.app, 140, 40);
    assert!(shown.contains("TV da sala") && shown.contains(TV) && shown.contains("1h 2min"), "{shown}");

    s.press(KeyCode::Char('/'));
    typed(&mut s.app, "sala");
    assert_eq!(s.app.visible_devices().len(), 1);
    s.press(KeyCode::Enter);
    s.press(KeyCode::Char('b'));
    assert!(s.app.confirm.is_some());
    s.press(KeyCode::Tab);
    s.press(KeyCode::Enter);
    s.until(|app| app.devices.iter().any(|d| d.blocked)).await;
    assert!(fake.state().filter.contains_key(TV));

    s.runner.close(&mut s.rx).await;
    assert!(fake.state().posts.last().unwrap().path.contains("logout"));
    assert_eq!(store.0.lock().unwrap().password, PASSWORD);
}

#[tokio::test]
async fn quitting_right_away_finishes_the_write_and_logs_out() {
    let fake = FakeRouter::start().await;
    fake.state().slow_login = true;
    fake.state().filter_off = true;
    let login = Login { host: fake.host.clone(), user: "admin".into(), password: PASSWORD.into() };
    for write in [false, true] {
        let (tx, mut rx) = unbounded_channel();
        let mut runner = Runner::new(Arc::new(MemoryStore::default()), tx);
        runner.run(Effect::Login { login: login.clone(), remember: true });
        if write {
            let mut app = App::new(Login::default());
            let session = rx.recv().await.unwrap();
            runner.event(session, &mut app);
            runner.run(Effect::Write(Write::Block { mac: TV.into(), name: "TV".into() }));
        }
        runner.close(&mut rx).await;
        assert!(fake.state().posts.last().unwrap().path.contains("logout"));
    }
    assert!(fake.state().filter.contains_key(TV) && !fake.state().filter_off);
}

#[test]
fn login_fits_in_80x24() {
    let mut app = App::new(Login::default());
    app.open_tool(Screen::Router);
    app.update(Msg::LoginFailed { message: "erro ".repeat(20), refused: true });
    let shown = screen(&mut app, 80, 24);
    for text in ["Entrar no roteador", "Lembrar neste computador", " Entrar ", "╰"] {
        assert!(shown.contains(text), "{shown}");
    }
}

#[test]
fn focus_starts_where_typing_is_needed() {
    let login = |user: &str, password: &str| Login { host: "h".into(), user: user.into(), password: password.into() };
    let focus = |l| {
        let mut app = App::new(l);
        app.open_tool(Screen::Router);
        app.login.unwrap().focus
    };
    assert_eq!(focus(login("", "")), LoginFocus::User);
    assert_eq!(focus(login("admin", "")), LoginFocus::Password);
    assert_eq!(focus(login("admin", "x")), LoginFocus::Enter);
}

#[test]
fn home_opens_the_router_and_esc_returns() {
    let mut app = App::new(Login::default());
    assert_eq!(app.screen, Screen::Home);
    assert!(app.login.is_none());

    // Enter abre o Roteador e pede login (sem sessão).
    assert_eq!(press(&mut app, KeyCode::Enter), None);
    assert_eq!(app.screen, Screen::Router);
    assert!(app.login.is_some());

    // Esc no login volta à Home, sem fechar a sessão.
    press(&mut app, KeyCode::Esc);
    assert_eq!(app.screen, Screen::Home);
    assert!(app.login.is_none());

    // Descoberta agora abre e dispara uma varredura.
    press(&mut app, KeyCode::Down);
    assert_eq!(press(&mut app, KeyCode::Enter), Some(Effect::Discover));
    assert_eq!(app.screen, Screen::Discover);
    assert!(app.discovering);

    // Voltar e tentar uma ferramenta ainda não disponível avisa "em breve".
    press(&mut app, KeyCode::Esc);
    press(&mut app, KeyCode::Down); // Tráfego
    press(&mut app, KeyCode::Down); // Ofensivo
    assert_eq!(press(&mut app, KeyCode::Enter), None);
    assert_eq!(app.screen, Screen::Home);
    assert!(app.toasts.iter().any(|t| t.text.contains("Em breve")));
}

#[test]
fn home_lists_the_tools() {
    let mut app = App::new(Login::default());
    let shown = screen(&mut app, 80, 24);
    for text in ["minerouter", "Roteador", "Descoberta", "Tráfego", "Ofensivo", "em breve"] {
        assert!(shown.contains(text), "{shown}");
    }
}

#[test]
fn password_is_never_drawn() {
    let mut app = App::new(Login { host: "h".into(), user: "u".into(), password: "segredo".into() });
    app.open_tool(Screen::Router);
    let shown = screen(&mut app, 80, 24);
    assert!(!shown.contains("segredo") && shown.contains("•••••••"));
}

#[test]
fn selection_follows_the_device() {
    let mut app = main_screen(vec![device("01", "a"), device("02", "b")]);
    press(&mut app, KeyCode::Down);
    app.update(Msg::Devices(vec![device("00", "novo"), device("01", "a"), device("02", "b")]));
    assert_eq!(app.selected_device().unwrap().mac, "02");
}

#[test]
fn dangerous_actions_default_to_cancel() {
    let mut app = main_screen(vec![device("01", "a")]);
    app.update(Msg::Wifi(vec![Radio { domain: "R.1".into(), band: "2.4GHz".into(), enabled: true }], vec![]));
    let reboot = KeyEvent::new(KeyCode::Char('r'), KeyModifiers::CONTROL);
    for open in [KeyEvent::from(KeyCode::Char('b')), reboot] {
        app.key(open);
        assert!(app.confirm.is_some());
        assert_eq!(press(&mut app, KeyCode::Enter), None);
        assert!(app.confirm.is_none());
    }
    press(&mut app, KeyCode::Char('w'));
    assert!(app.confirm.is_none(), "rádio só na aba Wi-Fi");
    typed(&mut app, "3w");
    assert!(app.confirm.is_some());
    press(&mut app, KeyCode::Esc);
    assert!(app.confirm.is_none());
}

#[test]
fn mouse_clicks_reach_tabs_rows_and_dialog() {
    let mut app = main_screen(vec![device("01", "a"), device("02", "b")]);
    let click = |app: &mut App, wanted: Hit| {
        screen(app, 100, 24);
        let area = app.hits.iter().rev().find(|(_, hit)| *hit == wanted).expect("área clicável").0;
        let kind = MouseEventKind::Down(MouseButton::Left);
        app.mouse(MouseEvent { kind, column: area.x, row: area.y, modifiers: KeyModifiers::NONE })
    };
    click(&mut app, Hit::Row(1));
    assert_eq!(app.selected_device().unwrap().mac, "02");
    click(&mut app, Hit::Tab(Tab::Wifi));
    assert_eq!(app.tab, Tab::Wifi);
    click(&mut app, Hit::Tab(Tab::Devices));
    press(&mut app, KeyCode::Char('b'));
    assert!(matches!(click(&mut app, Hit::Confirm(true)), Some(Effect::Write(_))));
}

#[test]
fn narrow_terminal_scrolls_columns_and_rows() {
    let mut app =
        main_screen((0..50).map(|i| device(&format!("aa:bb:cc:dd:ee:{i:02}"), &format!("nome-{i}"))).collect());
    assert!(!screen(&mut app, 60, 20).contains("Conectado há"));
    for _ in 0..20 {
        press(&mut app, KeyCode::Right);
        screen(&mut app, 60, 20);
    }
    assert!(screen(&mut app, 60, 20).contains("Conectado há"));
    press(&mut app, KeyCode::End);
    assert!(screen(&mut app, 60, 20).contains("nome-49"));
}

#[test]
fn any_size_and_hostile_names_draw_without_panic() {
    let mut app = main_screen(vec![device("01", "\x1b[2J\n日本語🎉\u{200d}"), Device::default()]);
    app.search = Input::new("ção日本");
    app.notify(minerouter::app::Severity::Error, "aviso longo ".repeat(10));
    for step in ["1", "2", "3", "1b"] {
        typed(&mut app, step);
        app.search = Input::default();
        for (w, h) in [(1, 1), (2, 3), (5, 5), (20, 8), (80, 24), (300, 90)] {
            assert!(!screen(&mut app, w, h).contains('\x1b'));
            let mut login = App::new(Login { host: "日本".repeat(40), ..Login::default() });
            login.open_tool(Screen::Router);
            screen(&mut login, w, h);
        }
    }
}

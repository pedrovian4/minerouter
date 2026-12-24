//! Estado da TUI. Não faz E/S: teclas e mensagens entram, `Effect` sai para o `runner`.

use std::time::{Duration, Instant};

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::layout::{Position, Rect};

use crate::capture::Flow;
use crate::client::{Device, Radio, Ssid, Status, Wan};
use crate::discover::Host;
use crate::settings::Login;

#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    Quit,
    Login { login: Login, remember: bool },
    Load,
    Ping { name: String, ip: String },
    Discover,
    Capture,
    Write(Write),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Write {
    Block { mac: String, name: String },
    Unblock { mac: String, name: String },
    SetRadio { radio: Radio, enabled: bool },
    Reboot,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Severity {
    Info,
    Warning,
    Error,
}

#[derive(Debug)]
pub enum Msg {
    LoggedIn { base: String },
    LoginFailed { message: String, refused: bool },
    Devices(Vec<Device>),
    Status(Status),
    Wans(Vec<Wan>),
    Wifi(Vec<Radio>, Vec<Ssid>),
    Hosts(Vec<Host>),
    Flows(Vec<Flow>),
    Notify { text: String, severity: Severity, seconds: u64 },
}

impl Msg {
    pub fn notify(severity: Severity, text: impl Into<String>) -> Self {
        Self::Notify { text: text.into(), severity, seconds: 5 }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Input {
    pub value: String,
    /// Em caracteres, não em bytes.
    pub cursor: usize,
}

impl Input {
    pub fn new(value: impl Into<String>) -> Self {
        let value = value.into();
        Self { cursor: value.chars().count(), value }
    }

    fn byte(&self, position: usize) -> usize {
        self.value.char_indices().nth(position).map_or(self.value.len(), |(i, _)| i)
    }

    fn insert(&mut self, text: &str) {
        let clean: String = text.chars().filter(|c| !c.is_control()).collect();
        self.value.insert_str(self.byte(self.cursor), &clean);
        self.cursor += clean.chars().count();
    }

    fn remove(&mut self, position: usize) {
        if position < self.value.chars().count() {
            self.value.remove(self.byte(position));
        }
    }

    /// Devolve false se a tecla não é de edição.
    fn key(&mut self, key: KeyEvent) -> bool {
        let end = self.value.chars().count();
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        match key.code {
            KeyCode::Char('u') if ctrl => {
                self.value.drain(..self.byte(self.cursor));
                self.cursor = 0;
            }
            // AltGr chega como Ctrl+Alt em alguns terminais.
            KeyCode::Char(c) if !ctrl || key.modifiers.contains(KeyModifiers::ALT) => {
                self.insert(c.encode_utf8(&mut [0; 4]));
            }
            KeyCode::Backspace if self.cursor > 0 => {
                self.cursor -= 1;
                self.remove(self.cursor);
            }
            KeyCode::Backspace => {}
            KeyCode::Delete => self.remove(self.cursor),
            KeyCode::Left => self.cursor = self.cursor.saturating_sub(1),
            KeyCode::Right => self.cursor = (self.cursor + 1).min(end),
            KeyCode::Home => self.cursor = 0,
            KeyCode::End => self.cursor = end,
            _ => return false,
        }
        true
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoginFocus {
    Host,
    User,
    Password,
    Remember,
    Enter,
}

impl LoginFocus {
    const ORDER: [Self; 5] = [Self::Host, Self::User, Self::Password, Self::Remember, Self::Enter];

    fn step(self, by: usize) -> Self {
        let i = Self::ORDER.iter().position(|f| *f == self).unwrap_or(0);
        Self::ORDER[(i + by) % Self::ORDER.len()]
    }
}

pub struct LoginForm {
    pub host: Input,
    pub user: Input,
    pub password: Input,
    pub remember: bool,
    pub focus: LoginFocus,
    pub error: String,
    pub busy: bool,
}

impl LoginForm {
    fn input(&mut self) -> Option<&mut Input> {
        match self.focus {
            LoginFocus::Host => Some(&mut self.host),
            LoginFocus::User => Some(&mut self.user),
            LoginFocus::Password => Some(&mut self.password),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Devices,
    Wan,
    Wifi,
}

impl Tab {
    pub const ALL: [(Self, &str); 3] =
        [(Self::Devices, "1 Dispositivos"), (Self::Wan, "2 Conexão"), (Self::Wifi, "3 Wi-Fi")];
}

#[derive(Default)]
pub struct TableView {
    pub selected: usize,
    /// Primeira linha visível, ajustada no desenho.
    pub top: usize,
    /// Colunas roladas para a esquerda quando a tabela não cabe na tela.
    pub skip: usize,
    /// Linhas visíveis no último desenho, para PageUp e PageDown.
    pub page: usize,
}

pub struct Confirm {
    pub message: String,
    pub action: &'static str,
    pub yes: bool,
    write: Write,
}

pub struct Toast {
    pub text: String,
    pub severity: Severity,
    expires: Instant,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    Field(LoginFocus),
    Tab(Tab),
    Search,
    Row(usize),
    Key(KeyCode, KeyModifiers),
    Confirm(bool),
    HomeItem(usize),
}

/// Tela em que a TUI está. A Home é o menu de ferramentas; o Roteador é o admin de hoje.
/// As demais entram nas fases seguintes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    Home,
    Router,
    Discover,
    Traffic,
    Offensive,
}

impl Screen {
    /// Ferramentas do menu da Home, na ordem em que aparecem. O último campo diz se já está
    /// disponível; as futuras aparecem como "em breve".
    pub const ALL: [(Self, &'static str, &'static str, bool); 4] = [
        (Self::Router, "Roteador", "gerenciar o admin do roteador", true),
        (Self::Discover, "Descoberta", "quem e o quê está na rede", true),
        (Self::Traffic, "Tráfego", "vazão e captura de pacotes", true),
        (Self::Offensive, "Ofensivo", "varredura, MITM e Wi-Fi", true),
    ];
}

pub struct App {
    pub screen: Screen,
    pub home_selected: usize,
    /// `None` depois que o login dá certo.
    pub login: Option<LoginForm>,
    /// Login salvo, para pré-preencher o formulário quando o Roteador for aberto.
    saved: Login,
    pub base: String,
    pub tab: Tab,
    pub searching: bool,
    pub search: Input,
    pub devices: Vec<Device>,
    pub status: Option<Status>,
    pub wans: Vec<Wan>,
    pub radios: Vec<Radio>,
    pub ssids: Vec<Ssid>,
    pub hosts: Vec<Host>,
    pub discovering: bool,
    pub flows: Vec<Flow>,
    pub capturing: bool,
    pub devices_view: TableView,
    pub wans_view: TableView,
    pub radios_view: TableView,
    pub hosts_view: TableView,
    pub flows_view: TableView,
    pub confirm: Option<Confirm>,
    pub toasts: Vec<Toast>,
    /// Áreas clicáveis, refeitas a cada desenho. A última é a que está por cima.
    pub hits: Vec<(Rect, Hit)>,
}

impl App {
    pub fn new(saved: Login) -> Self {
        Self {
            screen: Screen::Home,
            home_selected: 0,
            login: None,
            saved,
            base: String::new(),
            tab: Tab::Devices,
            searching: false,
            search: Input::default(),
            devices: Vec::new(),
            status: None,
            wans: Vec::new(),
            radios: Vec::new(),
            ssids: Vec::new(),
            hosts: Vec::new(),
            discovering: false,
            flows: Vec::new(),
            capturing: false,
            devices_view: TableView::default(),
            wans_view: TableView::default(),
            radios_view: TableView::default(),
            hosts_view: TableView::default(),
            flows_view: TableView::default(),
            confirm: None,
            toasts: Vec::new(),
            hits: Vec::new(),
        }
    }

    fn login_form(saved: &Login) -> LoginForm {
        let focus = match (saved.user.is_empty(), saved.password.is_empty()) {
            (_, false) => LoginFocus::Enter,
            (false, true) => LoginFocus::Password,
            (true, true) => LoginFocus::User,
        };
        LoginForm {
            host: Input::new(saved.host.clone()),
            user: Input::new(saved.user.clone()),
            password: Input::new(saved.password.clone()),
            remember: true,
            focus,
            error: String::new(),
            busy: false,
        }
    }

    /// Abre uma ferramenta a partir da Home. O Roteador pede login quando não há sessão.
    pub fn open_tool(&mut self, screen: Screen) {
        self.screen = screen;
        if screen == Screen::Router && self.base.is_empty() && self.login.is_none() {
            self.login = Some(Self::login_form(&self.saved));
        }
    }

    /// Volta à Home sem fechar a sessão: reentrar no Roteador volta direto às abas.
    pub fn go_home(&mut self) {
        self.screen = Screen::Home;
    }

    /// Endereço do roteador pré-preenchido (o gateway da rede, quando detectado).
    pub fn gateway(&self) -> &str {
        &self.saved.host
    }

    fn open_selected(&mut self) -> Option<Effect> {
        let (screen, _, _, available) = Screen::ALL[self.home_selected];
        if !available {
            self.notify(Severity::Info, "Em breve.");
            return None;
        }
        self.open_tool(screen);
        match screen {
            Screen::Discover | Screen::Offensive => {
                self.discovering = true;
                Some(Effect::Discover)
            }
            Screen::Traffic => {
                self.capturing = true;
                Some(Effect::Capture)
            }
            _ => None,
        }
    }

    fn home_key(&mut self, key: KeyEvent) -> Option<Effect> {
        match key.code {
            KeyCode::Char('q') => return Some(Effect::Quit),
            KeyCode::Up => self.home_selected = self.home_selected.saturating_sub(1),
            KeyCode::Down => self.home_selected = (self.home_selected + 1).min(Screen::ALL.len() - 1),
            KeyCode::Char(c @ '1'..='4') => {
                let index = (c.to_digit(10).unwrap_or(0) - 1) as usize;
                if index < Screen::ALL.len() {
                    self.home_selected = index;
                    return self.open_selected();
                }
            }
            KeyCode::Enter | KeyCode::Char(' ') => return self.open_selected(),
            _ => {}
        }
        None
    }

    pub fn visible_devices(&self) -> Vec<&Device> {
        let term = self.search.value.trim().to_lowercase();
        let matches = |d: &&Device| {
            [&d.name, &d.kind, &d.mac].into_iter().chain(&d.ips).any(|field| field.to_lowercase().contains(&term))
        };
        self.devices.iter().filter(matches).collect()
    }

    pub fn selected_device(&self) -> Option<&Device> {
        self.visible_devices().get(self.devices_view.selected).copied()
    }

    /// Altera a lista ou o filtro sem trocar o aparelho selecionado.
    fn keeping_selection(&mut self, change: impl FnOnce(&mut Self)) {
        let mac = self.selected_device().map(|d| d.mac.clone());
        change(self);
        self.devices_view.selected =
            self.visible_devices().iter().position(|d| Some(&d.mac) == mac.as_ref()).unwrap_or(0);
    }

    pub fn notify(&mut self, severity: Severity, text: impl Into<String>) {
        self.update(Msg::notify(severity, text));
    }

    /// Descarta avisos vencidos.
    pub fn tick(&mut self, now: Instant) {
        self.toasts.retain(|t| t.expires > now);
    }

    pub fn update(&mut self, msg: Msg) {
        match msg {
            Msg::LoggedIn { base } => {
                self.login = None;
                self.base = base;
            }
            Msg::LoginFailed { message, refused } => {
                if let Some(form) = &mut self.login {
                    form.error = message;
                    form.busy = false;
                    if refused {
                        form.focus = LoginFocus::Password;
                    }
                }
            }
            Msg::Devices(devices) => self.keeping_selection(|app| app.devices = devices),
            Msg::Status(status) => self.status = Some(status),
            Msg::Wans(wans) => {
                self.wans_view.selected = self.wans_view.selected.min(wans.len().saturating_sub(1));
                self.wans = wans;
            }
            Msg::Wifi(radios, ssids) => {
                self.radios_view.selected = self.radios_view.selected.min(radios.len().saturating_sub(1));
                (self.radios, self.ssids) = (radios, ssids);
            }
            Msg::Hosts(hosts) => {
                self.hosts_view.selected = self.hosts_view.selected.min(hosts.len().saturating_sub(1));
                self.hosts = hosts;
                self.discovering = false;
            }
            Msg::Flows(flows) => {
                self.flows_view.selected = self.flows_view.selected.min(flows.len().saturating_sub(1));
                self.flows = flows;
                self.capturing = false;
            }
            Msg::Notify { text, severity, seconds } => {
                let expires = Instant::now() + Duration::from_secs(seconds);
                self.toasts.push(Toast { text, severity, expires });
            }
        }
    }

    pub fn paste(&mut self, text: &str) {
        if let Some(form) = &mut self.login {
            if let Some(input) = form.input() {
                input.insert(text);
            }
        } else if self.searching && self.confirm.is_none() {
            self.keeping_selection(|app| app.search.insert(text));
        }
    }

    pub fn key(&mut self, key: KeyEvent) -> Option<Effect> {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        if ctrl && matches!(key.code, KeyCode::Char('c' | 'q')) {
            return Some(Effect::Quit);
        }
        if self.login.is_some() {
            self.login_key(key)
        } else if self.confirm.is_some() {
            self.confirm_key(key)
        } else {
            match self.screen {
                Screen::Home => self.home_key(key),
                Screen::Router => self.main_key(key),
                Screen::Discover => self.discover_key(key),
                Screen::Traffic => self.traffic_key(key),
                Screen::Offensive => self.discover_key(key),
            }
        }
    }

    fn traffic_key(&mut self, key: KeyEvent) -> Option<Effect> {
        if key.modifiers.contains(KeyModifiers::CONTROL) {
            return None;
        }
        match key.code {
            KeyCode::Char('q') => return Some(Effect::Quit),
            KeyCode::Esc => self.go_home(),
            KeyCode::Char('r') => {
                self.capturing = true;
                return Some(Effect::Capture);
            }
            KeyCode::Up | KeyCode::Down | KeyCode::PageUp | KeyCode::PageDown | KeyCode::Home | KeyCode::End => {
                Self::navigate_table(&mut self.flows_view, self.flows.len(), key.code);
            }
            _ => {}
        }
        None
    }

    fn discover_key(&mut self, key: KeyEvent) -> Option<Effect> {
        if key.modifiers.contains(KeyModifiers::CONTROL) {
            return None;
        }
        match key.code {
            KeyCode::Char('q') => return Some(Effect::Quit),
            KeyCode::Esc => self.go_home(),
            KeyCode::Char('r') => {
                self.discovering = true;
                return Some(Effect::Discover);
            }
            KeyCode::Up | KeyCode::Down | KeyCode::PageUp | KeyCode::PageDown | KeyCode::Home | KeyCode::End => {
                Self::navigate_table(&mut self.hosts_view, self.hosts.len(), key.code);
            }
            _ => {}
        }
        None
    }

    fn navigate_table(view: &mut TableView, len: usize, code: KeyCode) {
        let last = len.saturating_sub(1);
        let row = view.selected;
        view.selected = match code {
            KeyCode::Up => row.saturating_sub(1),
            KeyCode::Down => row + 1,
            KeyCode::PageUp => row.saturating_sub(view.page.max(1)),
            KeyCode::PageDown => row + view.page.max(1),
            KeyCode::Home => 0,
            KeyCode::End => last,
            _ => row,
        }
        .min(last);
    }

    fn login_key(&mut self, key: KeyEvent) -> Option<Effect> {
        if key.code == KeyCode::Esc {
            self.login = None;
            self.go_home();
            return None;
        }
        let form = self.login.as_mut()?;
        match key.code {
            KeyCode::Tab | KeyCode::Down => form.focus = form.focus.step(1),
            KeyCode::BackTab | KeyCode::Up => form.focus = form.focus.step(LoginFocus::ORDER.len() - 1),
            KeyCode::Char(' ') | KeyCode::Enter if form.focus == LoginFocus::Remember => {
                form.remember = !form.remember;
            }
            KeyCode::Enter => return self.submit(),
            KeyCode::Char(' ') if form.focus == LoginFocus::Enter => return self.submit(),
            _ => {
                if let Some(input) = form.input() {
                    input.key(key);
                }
            }
        }
        None
    }

    fn submit(&mut self) -> Option<Effect> {
        let form = self.login.as_mut()?;
        // Já há um login em curso; repetir gastaria tentativas.
        if form.busy {
            return None;
        }
        let login = Login {
            host: form.host.value.trim().into(),
            user: form.user.value.trim().into(),
            password: form.password.value.clone(),
        };
        if login.host.is_empty() || login.user.is_empty() || login.password.is_empty() {
            form.error = "Preencha todos os campos.".into();
            return None;
        }
        form.busy = true;
        form.error.clear();
        Some(Effect::Login { login, remember: form.remember })
    }

    fn confirm_key(&mut self, key: KeyEvent) -> Option<Effect> {
        let confirm = self.confirm.as_mut()?;
        match key.code {
            KeyCode::Esc => self.confirm = None,
            KeyCode::Tab | KeyCode::BackTab | KeyCode::Left | KeyCode::Right => confirm.yes = !confirm.yes,
            KeyCode::Enter | KeyCode::Char(' ') => {
                let yes = confirm.yes;
                return self.answer(yes);
            }
            _ => {}
        }
        None
    }

    fn answer(&mut self, yes: bool) -> Option<Effect> {
        let confirm = self.confirm.take()?;
        yes.then_some(Effect::Write(confirm.write))
    }

    fn main_key(&mut self, key: KeyEvent) -> Option<Effect> {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        if ctrl && key.code == KeyCode::Char('r') {
            let text = "Reiniciar o roteador? A internet da casa cai por alguns minutos.";
            self.ask(text.into(), "Reiniciar", Write::Reboot);
            return None;
        }
        if self.searching {
            match key.code {
                KeyCode::Esc | KeyCode::Enter | KeyCode::Tab | KeyCode::BackTab | KeyCode::Down => {
                    self.searching = false;
                }
                _ => self.keeping_selection(|app| {
                    app.search.key(key);
                }),
            }
            return None;
        }
        if ctrl {
            return None;
        }
        match key.code {
            KeyCode::Char('q') => return Some(Effect::Quit),
            KeyCode::Esc => self.go_home(),
            KeyCode::Char('r') => return Some(Effect::Load),
            KeyCode::Char('1') => self.tab = Tab::Devices,
            KeyCode::Char('2') => self.tab = Tab::Wan,
            KeyCode::Char('3') => self.tab = Tab::Wifi,
            KeyCode::Char('/') => {
                self.tab = Tab::Devices;
                self.searching = true;
            }
            KeyCode::Char('p') => return self.ping(),
            KeyCode::Char('b') => self.ask_block(),
            KeyCode::Char('w') => self.ask_radio(),
            code => self.navigate(code),
        }
        None
    }

    fn navigate(&mut self, code: KeyCode) {
        let (len, view) = match self.tab {
            Tab::Devices => (self.visible_devices().len(), &mut self.devices_view),
            Tab::Wan => (self.wans.len(), &mut self.wans_view),
            Tab::Wifi => (self.radios.len(), &mut self.radios_view),
        };
        let last = len.saturating_sub(1);
        let row = view.selected;
        view.selected = match code {
            KeyCode::Up => row.saturating_sub(1),
            KeyCode::Down => row + 1,
            KeyCode::PageUp => row.saturating_sub(view.page.max(1)),
            KeyCode::PageDown => row + view.page.max(1),
            KeyCode::Home => 0,
            KeyCode::End => last,
            _ => row,
        }
        .min(last);
        match code {
            KeyCode::Left => view.skip = view.skip.saturating_sub(1),
            // O desenho limita ao que falta aparecer.
            KeyCode::Right => view.skip += 1,
            _ => {}
        }
    }

    fn on_tab(&mut self, tab: Tab) -> bool {
        if self.tab != tab {
            self.notify(Severity::Warning, "Essa ação vale em outra aba.");
        }
        self.tab == tab
    }

    fn ask(&mut self, message: String, action: &'static str, write: Write) {
        self.confirm = Some(Confirm { message, action, yes: false, write });
    }

    fn ping(&mut self) -> Option<Effect> {
        if !self.on_tab(Tab::Devices) {
            return None;
        }
        let device = self.selected_device()?;
        let name = label(device).to_string();
        let Some(ip) = device.ipv4().map(String::from) else {
            self.notify(Severity::Warning, "Este aparelho não tem IPv4.");
            return None;
        };
        self.notify(Severity::Info, format!("Testando {ip}..."));
        Some(Effect::Ping { name, ip })
    }

    fn ask_block(&mut self) {
        if !self.on_tab(Tab::Devices) {
            return;
        }
        let Some(device) = self.selected_device().cloned() else { return };
        let message = |verb| format!("{verb} {} ({})?", label(&device), device.mac);
        let (mac, name) = (device.mac.clone(), device.name.clone());
        if device.blocked {
            self.ask(message("Liberar"), "Liberar", Write::Unblock { mac, name });
        } else {
            self.ask(message("Bloquear"), "Bloquear", Write::Block { mac, name });
        }
    }

    fn ask_radio(&mut self) {
        if !self.on_tab(Tab::Wifi) {
            return;
        }
        let Some(radio) = self.radios.get(self.radios_view.selected).cloned() else { return };
        let (verb, warning) = if radio.enabled {
            ("Desligar", "\nQuem estiver nessa rede cai, talvez este computador também.")
        } else {
            ("Ligar", "")
        };
        let message = format!("{verb} o Wi-Fi {}?{warning}", radio.band);
        let enabled = !radio.enabled;
        self.ask(message, verb, Write::SetRadio { radio, enabled });
    }

    pub fn mouse(&mut self, event: MouseEvent) -> Option<Effect> {
        match event.kind {
            MouseEventKind::ScrollUp | MouseEventKind::ScrollDown => {
                if self.login.is_none() && self.confirm.is_none() {
                    let up = event.kind == MouseEventKind::ScrollUp;
                    self.navigate(if up { KeyCode::Up } else { KeyCode::Down });
                }
                None
            }
            MouseEventKind::Down(MouseButton::Left) => {
                let at = Position::new(event.column, event.row);
                let hit = self.hits.iter().rev().find(|(area, _)| area.contains(at))?.1;
                self.click(hit)
            }
            _ => None,
        }
    }

    fn click(&mut self, hit: Hit) -> Option<Effect> {
        match hit {
            Hit::HomeItem(index) => {
                self.home_selected = index;
                return self.open_selected();
            }
            Hit::Field(focus) => {
                let form = self.login.as_mut()?;
                form.focus = focus;
                match focus {
                    LoginFocus::Remember => form.remember = !form.remember,
                    LoginFocus::Enter => return self.submit(),
                    _ => {}
                }
            }
            Hit::Tab(tab) => {
                self.tab = tab;
                self.searching = false;
            }
            Hit::Search => self.searching = true,
            Hit::Row(row) => {
                self.searching = false;
                match self.tab {
                    Tab::Devices => self.devices_view.selected = row,
                    Tab::Wan => self.wans_view.selected = row,
                    Tab::Wifi => self.radios_view.selected = row,
                }
            }
            Hit::Key(code, modifiers) => {
                self.searching = false;
                return self.key(KeyEvent::new(code, modifiers));
            }
            Hit::Confirm(yes) => return self.answer(yes),
        }
        None
    }
}

/// Nome do aparelho ou, na falta dele, o MAC.
fn label(device: &Device) -> &str {
    if device.name.is_empty() { &device.mac } else { &device.name }
}

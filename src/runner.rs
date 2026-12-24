//! Laço da TUI: executa os `Effect` do `App` e devolve os resultados como `Event`.

use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::Context;
use crossterm::event::{
    DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste, EnableMouseCapture, Event as Input, EventStream,
};
use crossterm::execute;
use futures_util::StreamExt;
use tokio::signal::unix::{SignalKind, signal};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};
use tokio::task::{JoinHandle, JoinSet};
use tokio::time::{MissedTickBehavior, interval, timeout};

use crate::app::{App, Effect, Msg, Severity, Write};
use crate::client::{Router, RouterError};
use crate::net::{default_gateway, ping};
use crate::settings::{Login, Store, SystemStore};
use crate::ui;

const REFRESH: Duration = Duration::from_secs(30);

pub enum Event {
    Session(Router),
    App(Msg),
    Reload,
}

pub struct Runner {
    store: Arc<dyn Store>,
    tx: UnboundedSender<Event>,
    router: Option<Router>,
    load: Option<JoinHandle<()>>,
    ping: Option<JoinHandle<()>>,
    discover: Option<JoinHandle<()>>,
    capture: Option<JoinHandle<()>>,
    /// Login e escritas: não podem ser cortados no meio quando a TUI fecha.
    pending: JoinSet<()>,
}

fn replace(slot: &mut Option<JoinHandle<()>>, task: JoinHandle<()>) {
    if let Some(old) = slot.replace(task) {
        old.abort();
    }
}

impl Runner {
    pub fn new(store: Arc<dyn Store>, tx: UnboundedSender<Event>) -> Self {
        Self { store, tx, router: None, load: None, ping: None, discover: None, capture: None, pending: JoinSet::new() }
    }

    pub fn event(&mut self, event: Event, app: &mut App) {
        match event {
            Event::App(msg) => app.update(msg),
            Event::Reload => self.reload(),
            Event::Session(router) => {
                app.update(Msg::LoggedIn { base: router.base().into() });
                self.router = Some(router);
                self.reload();
            }
        }
    }

    /// `Effect::Quit` é tratado por quem controla o laço.
    pub fn run(&mut self, effect: Effect) {
        while self.pending.try_join_next().is_some() {}
        let tx = self.tx.clone();
        match effect {
            Effect::Quit => {}
            Effect::Login { login, remember } => {
                self.pending.spawn(sign_in(login, remember, self.store.clone(), tx));
            }
            Effect::Load => self.reload(),
            Effect::Ping { name, ip } => replace(
                &mut self.ping,
                tokio::spawn(async move {
                    let text = format!("{name}: {}", ping(&ip).await);
                    let _ = tx.send(Event::App(Msg::Notify { text, severity: Severity::Info, seconds: 10 }));
                }),
            ),
            Effect::Discover => replace(
                &mut self.discover,
                tokio::spawn(async move {
                    let hosts = crate::discover::discover_hosts().await;
                    let _ = tx.send(Event::App(Msg::Hosts(hosts)));
                }),
            ),
            Effect::Capture => replace(
                &mut self.capture,
                tokio::spawn(async move {
                    let Some(iface) = crate::net::default_interface() else {
                        let _ = tx.send(Event::App(Msg::notify(Severity::Error, "Sem interface de rede ativa.")));
                        return;
                    };
                    let msg = match crate::capture::top_talkers(&iface, 100).await {
                        Ok(flows) => Msg::Flows(flows),
                        Err(e) => Msg::notify(Severity::Error, e),
                    };
                    let _ = tx.send(Event::App(msg));
                }),
            ),
            Effect::Write(write) => {
                if let Some(router) = self.router.clone() {
                    self.pending.spawn(apply(router, write, tx));
                }
            }
        }
    }

    pub fn reload(&mut self) {
        if let Some(router) = self.router.clone() {
            replace(&mut self.load, tokio::spawn(load(router, self.tx.clone())));
        }
    }

    /// Espera o que está em curso e encerra a sessão, mesmo a de um login recém-aceito.
    pub async fn close(&mut self, rx: &mut UnboundedReceiver<Event>) {
        for task in [self.load.take(), self.ping.take(), self.discover.take(), self.capture.take()].into_iter().flatten() {
            task.abort();
        }
        let _ = timeout(Duration::from_secs(10), async { while self.pending.join_next().await.is_some() {} }).await;
        while let Ok(event) = rx.try_recv() {
            if let Event::Session(router) = event {
                self.router = Some(router);
            }
        }
        if let Some(router) = self.router.take() {
            router.close().await;
        }
    }
}

async fn sign_in(login: Login, remember: bool, store: Arc<dyn Store>, tx: UnboundedSender<Event>) {
    let result = async {
        let router = Router::new(&login.host)?;
        router.login(&login.user, &login.password).await?;
        Ok(router)
    }
    .await;
    let router = match result {
        Ok(router) => router,
        Err(e) => {
            let e: RouterError = e;
            let msg = Msg::LoginFailed { message: e.to_string(), refused: e == RouterError::Login };
            let _ = tx.send(Event::App(msg));
            return;
        }
    };
    let _ = tx.send(Event::Session(router));
    let saved = tokio::task::spawn_blocking(move || {
        if remember {
            store.save(&login)
        } else {
            store.forget(&login);
            Ok(())
        }
    })
    .await;
    if let Ok(Err(message)) = saved {
        let _ = tx.send(Event::App(Msg::notify(Severity::Warning, message)));
    }
}

/// Blocos independentes: uma página que mudou de formato não derruba as outras.
async fn load(router: Router, tx: UnboundedSender<Event>) {
    let send = |msg| {
        let _ = tx.send(Event::App(msg));
    };
    for step in 0..3 {
        let result = match step {
            0 => router.devices().await.map(|d| send(Msg::Devices(d))),
            1 => match router.status().await {
                Ok(status) => {
                    send(Msg::Status(status));
                    router.wans().await.map(|w| send(Msg::Wans(w)))
                }
                Err(e) => Err(e),
            },
            _ => router.wifi().await.map(|(radios, ssids)| send(Msg::Wifi(radios, ssids))),
        };
        match result {
            Ok(()) => {}
            Err(e @ RouterError::Login) => return send(Msg::notify(Severity::Error, e.to_string())),
            Err(e) => send(Msg::notify(Severity::Error, format!("Falha ao atualizar: {e}"))),
        }
    }
}

async fn apply(router: Router, write: Write, tx: UnboundedSender<Event>) {
    let label = |mac: &str, name: &str| if name.is_empty() { mac.to_string() } else { name.to_string() };
    let (result, success) = match &write {
        Write::Block { mac, name } => (router.block(mac, name).await, format!("{}: bloqueado.", label(mac, name))),
        Write::Unblock { mac, name } => (router.unblock(mac).await, format!("{}: liberado.", label(mac, name))),
        Write::SetRadio { radio, enabled } => {
            (router.set_radio(radio, *enabled).await, format!("Comando enviado ao rádio {}.", radio.band))
        }
        Write::Reboot => (router.reboot().await, "Roteador reiniciando.".into()),
    };
    let msg = match result {
        Ok(()) => Msg::notify(Severity::Info, success),
        Err(e) => Msg::notify(Severity::Error, e.to_string()),
    };
    let _ = tx.send(Event::App(msg));
    if write != Write::Reboot {
        let _ = tx.send(Event::Reload);
    }
}

pub async fn run() -> anyhow::Result<()> {
    let store: Arc<dyn Store> = Arc::new(SystemStore);
    let mut saved = tokio::task::spawn_blocking({
        let store = store.clone();
        move || store.load()
    })
    .await?;
    if saved.host.is_empty() {
        saved.host = default_gateway();
    }
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let mut runner = Runner::new(store, tx);
    let mut app = App::new(saved);

    let mut terminal = ratatui::try_init().context("não foi possível abrir a tela; rode num terminal interativo")?;
    let _ = execute!(std::io::stdout(), EnableMouseCapture, EnableBracketedPaste);
    let result = events(&mut terminal, &mut app, &mut runner, &mut rx).await;
    let _ = execute!(std::io::stdout(), DisableMouseCapture, DisableBracketedPaste);
    ratatui::restore();
    runner.close(&mut rx).await;
    result
}

async fn events(
    terminal: &mut ratatui::DefaultTerminal,
    app: &mut App,
    runner: &mut Runner,
    rx: &mut UnboundedReceiver<Event>,
) -> anyhow::Result<()> {
    let mut input = EventStream::new();
    let mut tick = interval(Duration::from_millis(250));
    let mut refresh = interval(REFRESH);
    refresh.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let mut terminate = signal(SignalKind::terminate())?;
    let mut interrupt = signal(SignalKind::interrupt())?;
    let mut hangup = signal(SignalKind::hangup())?;
    loop {
        terminal.draw(|frame| ui::draw(app, frame))?;
        let effect = tokio::select! {
            event = input.next() => match event {
                None => return Ok(()),
                Some(event) => match event? {
                    Input::Key(key) if !key.is_release() => app.key(key),
                    Input::Mouse(mouse) => app.mouse(mouse),
                    Input::Paste(text) => {
                        app.paste(&text);
                        None
                    }
                    _ => None,
                },
            },
            Some(event) = rx.recv() => {
                if matches!(event, Event::Session(_)) {
                    refresh.reset();
                }
                runner.event(event, app);
                None
            }
            _ = tick.tick() => {
                app.tick(Instant::now());
                None
            }
            _ = refresh.tick() => {
                runner.reload();
                None
            }
            _ = terminate.recv() => Some(Effect::Quit),
            _ = interrupt.recv() => Some(Effect::Quit),
            _ = hangup.recv() => Some(Effect::Quit),
        };
        match effect {
            Some(Effect::Quit) => return Ok(()),
            Some(effect) => runner.run(effect),
            None => {}
        }
    }
}

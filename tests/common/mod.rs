//! Imita o firmware por TCP: token de uso único e sessão vencida com HTTP 200.
#![allow(dead_code)]

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};

use base64::{Engine, prelude::BASE64_STANDARD};
use minerouter::client::Router;
use minerouter::settings::{Login, Store};
use reqwest::Url;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};

pub const PASSWORD: &str = "s&nh@#ç";
pub const TV: &str = "aa:bb:cc:00:00:01";
const EXPIRED: &str = "<script>var pageName = '/';top.location.replace(pageName);</script>";

type Fields = HashMap<String, String>;

pub struct Post {
    pub path: String,
    pub query: Fields,
    pub body: Fields,
}

#[derive(Default)]
pub struct State {
    pub sid: u32,
    pub logins: u32,
    token: u32,
    pub filter: HashMap<String, String>,
    pub whitelist: bool,
    pub filter_off: bool,
    pub password_changed: bool,
    pub slow_login: bool,
    pub posts: Vec<Post>,
    /// Desvios do protocolo que o firmware real poderia recusar.
    pub violations: Vec<String>,
}

#[derive(Clone)]
pub struct FakeRouter {
    pub host: String,
    state: Arc<Mutex<State>>,
}

impl FakeRouter {
    pub async fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let fake = Self { host: listener.local_addr().unwrap().to_string(), state: Arc::default() };
        let server = fake.clone();
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                let server = server.clone();
                tokio::spawn(async move { server.serve(stream).await });
            }
        });
        fake
    }

    pub fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap()
    }

    pub async fn connect(&self) -> Router {
        let router = Router::new(&self.host).unwrap();
        router.login("admin", PASSWORD).await.unwrap();
        router
    }

    async fn serve(&self, stream: TcpStream) -> Option<()> {
        let mut stream = BufReader::new(stream);
        let mut line = String::new();
        stream.read_line(&mut line).await.ok()?;
        let mut parts = line.split(' ');
        let (method, target) = (parts.next()?.to_string(), parts.next()?.to_string());
        let mut headers = Fields::new();
        loop {
            let mut line = String::new();
            stream.read_line(&mut line).await.ok()?;
            let Some((name, value)) = line.trim_end().split_once(": ") else { break };
            headers.insert(name.into(), value.into());
        }
        let mut body = vec![0; headers.get("Content-Length").map_or(0, |v| v.parse().unwrap())];
        stream.read_exact(&mut body).await.ok()?;

        let url = Url::parse(&format!("http://x{target}")).unwrap();
        let form = Url::parse(&format!("http://x/?{}", String::from_utf8(body).unwrap())).unwrap();
        let fields = |url: &Url| url.query_pairs().into_owned().collect::<Fields>();
        let post = Post { path: url.path().into(), query: fields(&url), body: fields(&form) };
        if method == "POST" && !headers.contains_key("Content-Length") {
            self.state().violations.push(format!("{target}: POST sem Content-Length"));
        }
        if headers.get("Referer") != Some(&format!("http://{}/index.asp", self.host)) {
            self.state().violations.push(format!("{target}: Referer {:?}", headers.get("Referer")));
        }
        if post.path == "/login.cgi" && self.state().slow_login {
            tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        }
        let (cookie, text) = self.respond(post, headers.get("Cookie").map_or("", String::as_str));
        let response =
            format!("HTTP/1.1 200 OK\r\n{cookie}Content-Length: {}\r\nConnection: close\r\n\r\n{text}", text.len());
        stream.get_mut().write_all(response.as_bytes()).await.ok()
    }

    fn respond(&self, mut post: Post, cookie: &str) -> (String, String) {
        let mut s = self.state();
        let page = |text: &str| (String::new(), text.to_string());
        match post.path.as_str() {
            "/asp/GetRandCount.asp" => return page("\u{feff}abc\r\n"),
            "/login.cgi" => {
                s.logins += 1;
                if post.body["x.X_HW_Token"] != "abc" || cookie != "Cookie=body:Language:english:id=-1" {
                    s.violations.push("login sem token ou cookie inicial".into());
                }
                if s.password_changed || BASE64_STANDARD.decode(&post.body["PassWord"]).unwrap() != PASSWORD.as_bytes()
                {
                    return page("<html>login</html>");
                }
                s.sid += 1;
                let cookie = format!("Set-cookie: Cookie=sid={}:Language:english:id=1;path=/;HttpOnly\r\n", s.sid);
                return (cookie, "var pageName = 'index.asp';".into());
            }
            _ => {}
        }
        if !cookie.contains(&format!("sid={}:", s.sid)) {
            return page(EXPIRED);
        }
        if post.path.ends_with(".cgi") {
            let logout = post.path.contains("logout");
            if !logout && post.body.remove("x.X_HW_Token") != Some(format!("{:04x}", s.token)) {
                s.violations.push(format!("{}: token vencido", post.path));
            }
            if post.path.ends_with("add.cgi") {
                s.filter.insert(post.body["x.SourceMACAddress"].clone(), "F.1".into());
            } else if post.path.ends_with("del.cgi") {
                s.filter.retain(|_, domain| !post.body.contains_key(domain));
            } else if post.path.ends_with("macfilter/set.cgi") {
                s.filter_off = false;
            }
            s.posts.push(post);
            return page("");
        }
        if post.path.ends_with("GetLanUserDevInfo.asp") {
            return page(include_str!("../fixtures/devices.js"));
        }
        if post.path.ends_with("getassociateddeviceinfo.asp") {
            return page(include_str!("../fixtures/stations.js"));
        }
        s.token += 1;
        let rows: String =
            s.filter.iter().map(|(mac, d)| format!("new stMacFilter(\"{d}\",\"{mac}\",\"x\"),")).collect();
        page(&format!(
            "function stMacFilter(domain,MACAddress,DeviceAlias){{}}\n\
             function stRadio(domain,OperatingFrequencyBand,Enable){{}} new stRadio(\"W.Radio.2\",\"5GHz\",\"1\")\n\
             var enableFilter = '{}'; var Mode = '{}'; var HilinkStart = '1';\n\
             {rows} <input id=\"hwonttoken\" value=\"{:04x}\">",
            u8::from(!s.filter_off),
            u8::from(s.whitelist),
            s.token
        ))
    }
}

impl Drop for State {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            assert!(self.violations.is_empty(), "{:?}", self.violations);
        }
    }
}

/// Guarda o login em memória, longe da configuração e do chaveiro de verdade.
#[derive(Default)]
pub struct MemoryStore(pub Mutex<Login>);

impl MemoryStore {
    pub fn with(host: &str, password: &str) -> Arc<Self> {
        Arc::new(Self(Mutex::new(Login { host: host.into(), user: "admin".into(), password: password.into() })))
    }
}

impl Store for MemoryStore {
    fn load(&self) -> Login {
        self.0.lock().unwrap().clone()
    }
    fn save(&self, login: &Login) -> Result<(), String> {
        *self.0.lock().unwrap() = login.clone();
        Ok(())
    }
    fn forget(&self, _: &Login) {
        *self.0.lock().unwrap() = Login::default();
    }
}

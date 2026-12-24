//! Acesso remoto: serve o MCP por HTTP com autenticação por token.
//!
//! O MCP normal (`mcp::serve_stdio`) fala por stdio, local. Aqui o mesmo servidor é exposto
//! por HTTP (streamable), para o celular ou outro cliente alcançar. A autenticação é por
//! `Authorization: Bearer <token>`; o transporte criptografado fica por conta de um túnel
//! (Tailscale/WireGuard), como descrito em `workspace/10-acesso-remoto.md`.

use std::io;
use std::io::Read;
use std::sync::Arc;

use axum::Router;
use axum::extract::{Request, State};
use axum::http::{StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use rmcp::transport::streamable_http_server::session::local::LocalSessionManager;
use rmcp::transport::streamable_http_server::{StreamableHttpServerConfig, StreamableHttpService};

use crate::mcp::Server;
use crate::settings::Store;

/// Liga o servidor em `bind` (ex.: `127.0.0.1:4000` ou a interface do túnel) e serve o MCP.
/// Quando há uma URL alcançável pelo celular, imprime um QR com a conexão (URL + token).
pub async fn serve_remote(
    store: Arc<dyn Store>,
    bind: &str,
    token: Option<&str>,
    qr_url: Option<&str>,
) -> anyhow::Result<()> {
    let token = resolve_token(token);
    let listener = tokio::net::TcpListener::bind(bind).await?;
    let addr = listener.local_addr()?;
    eprintln!("minerouter: servidor MCP em http://{addr}/mcp");

    match reachable(bind, qr_url) {
        Some(url) => print_qr(&connection_payload(&url, &token)),
        None => eprintln!(
            "minerouter: não detectei o IP local; informe --qr-url (ex.: http://192.168.1.10:4000)."
        ),
    }

    serve(store, listener, token).await
}

/// URL que o celular alcança: `--qr-url`, senão o IP local na porta do `bind`.
fn reachable(bind: &str, qr_url: Option<&str>) -> Option<String> {
    if let Some(url) = qr_url.filter(|u| !u.is_empty()) {
        return Some(url.to_string());
    }
    let ip = crate::net::local_ip()?;
    let port = bind.rsplit(':').next().unwrap_or("4000");
    Some(format!("http://{ip}:{port}"))
}

/// Payload do QR: `minerouter://connect?url=...&token=...`.
fn connection_payload(url: &str, token: &str) -> String {
    format!("minerouter://connect?url={}&token={}", url_encode(url), url_encode(token))
}

fn print_qr(payload: &str) {
    use qrcode::render::unicode::Dense1x2;
    let Ok(code) = qrcode::QrCode::with_error_correction_level(payload.as_bytes(), qrcode::EcLevel::L) else {
        return;
    };
    // Dense1x2 empilha dois módulos por linha (meio bloco), deixando o QR compacto no terminal.
    let qr = code.render::<Dense1x2>().quiet_zone(false).build();
    eprintln!("{qr}");
    eprintln!("Escaneie o QR com o app minerouter para configurar a conexão.");
}

/// Percent-encoding mínimo, mantendo os caracteres seguros de um path/query.
fn url_encode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(byte as char),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// Núcleo: recebe o listener já ligado, o que facilita testar com porta efêmera.
pub async fn serve(store: Arc<dyn Store>, listener: tokio::net::TcpListener, token: Arc<str>) -> anyhow::Result<()> {
    let server = Server::new(store);
    let factory = server.clone();
    let service = StreamableHttpService::new(
        move || Ok::<Server, io::Error>(factory.clone()),
        Arc::new(LocalSessionManager::default()),
        StreamableHttpServerConfig::default(),
    );
    let app = Router::new()
        .route_service("/mcp", service)
        .layer(middleware::from_fn_with_state(token, require_token));
    axum::serve(listener, app).await?;
    server.close().await;
    Ok(())
}

fn resolve_token(token: Option<&str>) -> Arc<str> {
    token
        .map(str::to_string)
        .or_else(|| std::env::var("MINEROUTER_TOKEN").ok())
        .unwrap_or_else(|| {
            let generated = random_token();
            eprintln!("minerouter: token de acesso gerado (guarde-o): {generated}");
            generated
        })
        .into()
}

async fn require_token(State(token): State<Arc<str>>, request: Request, next: Next) -> Response {
    let authorized = request
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "))
        .is_some_and(|given| given == token.as_ref());
    if !authorized {
        return (StatusCode::UNAUTHORIZED, "token de acesso ausente ou inválido").into_response();
    }
    next.run(request).await
}

/// 64 caracteres hex de 32 bytes de `/dev/urandom`.
fn random_token() -> String {
    const HEX: &[u8] = b"0123456789abcdef";
    let mut bytes = [0u8; 32];
    if std::fs::File::open("/dev/urandom").and_then(|mut file| file.read_exact(&mut bytes)).is_err() {
        // Sem /dev/urandom (raro em Linux/macOS): valor não criptográfico, só para não travar.
        let nanos =
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos();
        return format!("{nanos:x}-{}", std::process::id());
    }
    let mut out = String::with_capacity(64);
    for byte in bytes {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0xf) as usize] as char);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn payload_is_scannable_and_decodable() {
        let payload = connection_payload("http://100.101.102.103:4000", "abc123");
        assert_eq!(payload, "minerouter://connect?url=http%3A%2F%2F100.101.102.103%3A4000&token=abc123");
    }

    #[test]
    fn url_encode_keeps_safe_chars() {
        assert_eq!(url_encode("azAZ09-_.~"), "azAZ09-_.~");
        assert_eq!(url_encode("http://a:b"), "http%3A%2F%2Fa%3Ab");
    }

    #[test]
    fn qr_url_has_priority_over_detection() {
        assert_eq!(
            reachable("0.0.0.0:4000", Some("http://100.101.102.103:4000")).as_deref(),
            Some("http://100.101.102.103:4000")
        );
        // Sem --qr-url, usa o IP local (não dá para afirmar o valor aqui, mas o porto vem do bind).
        let detected = reachable("0.0.0.0:5000", None);
        assert!(detected.is_none() || detected.as_deref().unwrap().ends_with(":5000"));
    }
}

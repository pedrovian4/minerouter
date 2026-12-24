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
pub async fn serve_remote(store: Arc<dyn Store>, bind: &str, token: Option<&str>) -> anyhow::Result<()> {
    let token = resolve_token(token);
    let listener = tokio::net::TcpListener::bind(bind).await?;
    let addr = listener.local_addr()?;
    eprintln!("minerouter: servidor MCP em http://{addr}/mcp");
    serve(store, listener, token).await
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

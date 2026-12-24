mod common;

use std::sync::Arc;

use common::MemoryStore;
use minerouter::remote;
use minerouter::settings::Store;
use tokio::net::TcpListener;

#[tokio::test]
async fn remote_requires_token() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let store: Arc<dyn Store> = Arc::new(MemoryStore::default());
    let token: Arc<str> = "segredo-teste".into();
    let task = tokio::spawn(remote::serve(store, listener, token.clone()));

    let client = reqwest::Client::new();
    let base = format!("http://{addr}/mcp");

    // Sem token: 401.
    let status = client.get(&base).send().await.unwrap().status();
    assert_eq!(status, reqwest::StatusCode::UNAUTHORIZED);

    // Token errado: 401.
    let status = client.get(&base).header("Authorization", "Bearer errado").send().await.unwrap().status();
    assert_eq!(status, reqwest::StatusCode::UNAUTHORIZED);

    // Token certo: passa da autenticação (o MCP responde, não é 401).
    let status =
        client.get(&base).header("Authorization", format!("Bearer {token}")).send().await.unwrap().status();
    assert_ne!(status, reqwest::StatusCode::UNAUTHORIZED);

    task.abort();
}

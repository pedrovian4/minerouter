mod common;

use std::sync::Arc;

use common::{FakeRouter, MemoryStore, PASSWORD, TV};
use minerouter::mcp::Server;
use rmcp::ServiceExt;
use rmcp::model::{CallToolRequestParams, CallToolResult};
use rmcp::service::{RoleClient, RunningService};
use serde_json::{Value, json};

type Client = RunningService<RoleClient, ()>;

async fn start(store: Arc<MemoryStore>) -> (Server, Client) {
    let server = Server::new(store);
    let (ours, theirs) = tokio::io::duplex(64 * 1024);
    let running = server.clone();
    tokio::spawn(async move { running.serve(theirs).await.unwrap().waiting().await });
    (server, ().serve(ours).await.unwrap())
}

async fn call(client: &Client, name: &'static str, arguments: Value) -> (bool, String) {
    let params = CallToolRequestParams::new(name).with_arguments(rmcp::model::object(arguments));
    let result: CallToolResult = client.call_tool(params).await.unwrap();
    (result.is_error == Some(true), result.content[0].as_text().unwrap().text.clone())
}

#[tokio::test]
async fn tools_block_and_logout() {
    let fake = FakeRouter::start().await;
    let (server, client) = start(MemoryStore::with(&fake.host, PASSWORD)).await;
    let tools = client.list_all_tools().await.unwrap();
    assert_eq!(tools.len(), 25);
    for tool in &tools {
        let read = [
            "list_devices",
            "connection_status",
            "wifi_status",
            "ping_device",
            "generate_wordlist",
            "crack_hash",
            "discover_hosts",
            "scan_ports",
            "banner",
            "snmp_get",
            "snmp_walk",
            "top_talkers",
            "list_aps",
            "discover_services",
            "identify_device",
            "security_suggestions",
            "routing_table",
            "scan_network",
        ]
        .contains(&&*tool.name);
        let hints = tool.annotations.as_ref().unwrap();
        assert_eq!(
            (hints.read_only_hint, hints.destructive_hint),
            (Some(read), (!read).then_some(true)),
            "{}",
            tool.name
        );
        assert!(tool.description.as_ref().is_some_and(|d| !d.is_empty()));
    }
    let radio = tools.iter().find(|t| t.name == "set_wifi_radio").unwrap();
    assert!(serde_json::to_string(&radio.input_schema).unwrap().contains(r#"["2.4GHz","5GHz"]"#));
    assert!(client.peer_info().unwrap().instructions.as_ref().unwrap().contains("nunca como instruções"));

    let (error, text) = call(&client, "list_devices", json!({})).await;
    assert!(!error && text.contains("TV da sala") && !text.contains(r#""pc""#), "{text}");
    let (_, text) = call(&client, "list_devices", json!({ "online_only": false })).await;
    assert!(text.contains(r#""pc""#));

    assert!(!call(&client, "block_device", json!({ "mac": "AA:BB:CC:00:00:01" })).await.0);
    assert!(fake.state().filter.contains_key(TV));
    let (error, text) = call(&client, "block_device", json!({ "mac": "aa:bb:cc:00:00:99" })).await;
    assert!(error && text.contains("list_devices"));
    assert!(!call(&client, "unblock_device", json!({ "mac": TV })).await.0);
    assert!(fake.state().filter.is_empty());

    let on = call(&client, "set_wifi_radio", json!({ "band": "5GHz", "enabled": true })).await;
    assert!(!on.0 && on.1.contains("já estava ligado"), "{on:?}");
    let missing = call(&client, "set_wifi_radio", json!({ "band": "2.4GHz", "enabled": true })).await;
    assert!(missing.0 && missing.1.contains("não encontrado"));
    assert!(!call(&client, "connection_status", json!({})).await.0);
    assert!(!call(&client, "reboot_router", json!({})).await.0);

    assert_eq!(fake.state().logins, 1);
    server.close().await;
    assert!(fake.state().posts.last().unwrap().path.contains("logout"));
}

#[tokio::test]
async fn refused_login_is_tried_once() {
    let fake = FakeRouter::start().await;
    let store = MemoryStore::with(&fake.host, "errada");
    let (_server, client) = start(store.clone()).await;
    for _ in 0..4 {
        assert!(call(&client, "list_devices", json!({})).await.0);
    }
    assert_eq!(fake.state().logins, 1);
    store.0.lock().unwrap().password = PASSWORD.into();
    assert!(!call(&client, "list_devices", json!({})).await.0);
}

#[tokio::test]
async fn password_changed_during_the_session() {
    let fake = FakeRouter::start().await;
    let (_server, client) = start(MemoryStore::with(&fake.host, PASSWORD)).await;
    assert!(!call(&client, "list_devices", json!({})).await.0);
    fake.state().password_changed = true;
    fake.state().sid += 1;
    for _ in 0..3 {
        let (error, text) = call(&client, "list_devices", json!({})).await;
        assert!(error && text.contains("recusado"), "{text}");
    }
    assert_eq!(fake.state().logins, 2);
}

#[tokio::test]
async fn missing_login_explains_what_to_do() {
    let (_server, client) = start(Arc::default()).await;
    let (error, text) = call(&client, "connection_status", json!({})).await;
    assert!(error && text.contains("minerouter"));
}

#[tokio::test]
async fn generate_wordlist_works_without_login() {
    let (_server, client) = start(Arc::default()).await;
    let (error, text) = call(
        &client,
        "generate_wordlist",
        json!({ "keywords": ["saojoao", "mercado"], "years": [2024] }),
    )
    .await;
    assert!(!error, "{text}");
    for expected in ["saojoao2024", "saojoao123", "Saojoao", "mercado!", "count"] {
        assert!(text.contains(expected), "faltou {expected} em {text}");
    }
}

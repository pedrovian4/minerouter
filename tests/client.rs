mod common;

use std::time::Duration;

use common::{FakeRouter, TV};
use minerouter::client::{Radio, Router, RouterError};

#[tokio::test]
async fn wrong_password_is_not_retried() {
    let fake = FakeRouter::start().await;
    let router = Router::new(&fake.host).unwrap();
    assert_eq!(router.login("admin", "errada").await, Err(RouterError::Login));
    assert_eq!(fake.state().logins, 1);
    assert_eq!(router.devices().await, Err(RouterError::Login));
    assert_eq!(fake.state().logins, 1);
}

#[tokio::test]
async fn expired_session_logs_in_once() {
    let fake = FakeRouter::start().await;
    let router = fake.connect().await;
    fake.state().sid += 1;
    assert_eq!(router.devices().await.unwrap().len(), 2);
    assert_eq!(fake.state().logins, 2);
}

#[tokio::test]
async fn changed_password_is_tried_once_even_if_the_reader_gives_up() {
    let fake = FakeRouter::start().await;
    let router = fake.connect().await;
    {
        let mut state = fake.state();
        (state.password_changed, state.slow_login) = (true, true);
        state.sid += 1;
    }
    let reader = router.clone();
    let task = tokio::spawn(async move { reader.devices().await });
    tokio::time::sleep(Duration::from_millis(100)).await;
    task.abort();
    for _ in 0..3 {
        assert_eq!(router.devices().await, Err(RouterError::Login));
    }
    assert_eq!(fake.state().logins, 2);
}

#[tokio::test]
async fn block_and_unblock() {
    let fake = FakeRouter::start().await;
    fake.state().filter_off = true;
    let router = fake.connect().await;
    router.block("AA-BB-CC-00-00-01", "TV").await.unwrap();
    assert!(!fake.state().filter_off);
    let devices = router.devices().await.unwrap();
    assert!(devices.iter().find(|d| d.mac == TV).unwrap().blocked);
    router.unblock(TV).await.unwrap();
    assert!(fake.state().filter.is_empty());
}

#[tokio::test]
async fn block_refuses_whitelist_mode() {
    let fake = FakeRouter::start().await;
    fake.state().whitelist = true;
    let router = fake.connect().await;
    let error = router.block(TV, "").await.unwrap_err();
    assert!(error.to_string().contains("lista branca"));
    assert!(fake.state().posts.is_empty());
}

#[tokio::test]
async fn radio_and_reboot_requests() {
    let fake = FakeRouter::start().await;
    let router = fake.connect().await;
    let domain = "InternetGatewayDevice.LANDevice.1.WiFi.Radio.2";
    let radio = Radio { domain: domain.into(), band: "5GHz".into(), enabled: true };
    router.set_radio(&radio, false).await.unwrap();
    router.reboot().await.unwrap();
    let state = fake.state();
    let [radio, reboot] = &state.posts[..] else { panic!() };
    assert_eq!(radio.query["y"], domain);
    assert!(radio.query["x"].ends_with("SetWifiCoverEnable"));
    let body = [("x.Enable", "0"), ("x.RadioInst", "2"), ("y.Enable", "0")];
    assert_eq!(radio.body, body.map(|(k, v)| (k.to_string(), v.to_string())).into());
    assert!(reboot.query["x"].ends_with("ResetBoard"));
    assert_eq!(reboot.query["RequestFile"], "../CustomApp/mainpage.asp");
}

#[tokio::test]
async fn close_logs_out_once() {
    let fake = FakeRouter::start().await;
    let router = fake.connect().await;
    router.close().await;
    router.close().await;
    let state = fake.state();
    assert_eq!(state.posts.iter().filter(|p| p.path == "/logout.cgi").count(), 1);
}

#[tokio::test]
async fn errors_are_readable() {
    assert!(Router::new("não é host").is_err());
    let closed = Router::new("127.0.0.1:1").unwrap();
    let error = closed.login("a", "b").await.unwrap_err().to_string();
    assert!(error.contains("Sem resposta de http://127.0.0.1:1"), "{error}");
}

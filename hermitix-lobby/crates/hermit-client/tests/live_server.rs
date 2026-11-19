//! 真机联调测试：需先启动服务端（scripts/dev-server.ps1 start）。
//! 服务端不可达时自动跳过，不阻塞 CI。
use hermit_client::AuthClient;

#[test]
fn live_register_login_devices() {
    let base = std::env::var("HERMIT_SERVER_URL").unwrap_or_else(|_| String::from("http://localhost:8081"));
    let up = reqwest::blocking::get(base.clone() + "/healthz")
        .map(|r| r.status().is_success())
        .unwrap_or(false);
    if !up {
        eprintln!("server not running at {base}; skipping live test");
        return;
    }
    let client = AuthClient::new(&base);
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis();
    let username = format!("live-{stamp}");
    let email = format!("{username}@hermit.test");

    let auth = client
        .register(&username, "pass-123456", Some(&email), Some("live-test"))
        .expect("register should succeed");
    assert!(!auth.token_pair.access_token.is_empty());
    assert!(!auth.token_pair.refresh_token.is_empty());

    let auth2 = client
        .login(&username, "pass-123456", Some("live-test"))
        .expect("login should succeed");
    let devices = client
        .devices(&auth2.token_pair.access_token)
        .expect("devices list should succeed");
    assert!(!devices.is_empty(), "at least one device after login");
}

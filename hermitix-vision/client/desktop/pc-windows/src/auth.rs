//! 账号密码登录（hermitix-htpc-server auth-plugin，统一信封 data.access）。

use reqwest::Client;

/// 登录成功返回 access_token；失败携带服务端 message 便于界面提示。
pub async fn login(base_url: &str, username: &str, password: &str) -> Result<String, String> {
    // 自审：30s 超时（默认无限——服务 hang 时线程永久阻塞）
    let client = Client::builder().timeout(std::time::Duration::from_secs(30)).build().expect("http client");
    let resp = client
        .post(format!("{}/api/auth/login", base_url))
        .json(&serde_json::json!({ "username": username, "password": password }))
        .send()
        .await
        .map_err(|e| format!("请求失败：{}", e))?;
    let json: serde_json::Value = resp
        .json()
        .await
        .map_err(|e| format!("响应解析失败：{}", e))?;
    if json["code"].as_str() != Some("ok") {
        let msg = json["message"].as_str().unwrap_or("登录被拒绝");
        return Err(msg.to_string());
    }
    Ok(json["data"]["access"]
        .as_str()
        .unwrap_or_default()
        .to_string())
}


/// 记忆登录（remember=true）：返回 (access, refresh)；refresh 持久化后供静默续期。
pub async fn login_full(base_url: &str, username: &str, password: &str) -> Result<(String, String), String> {
    // 自审：30s 超时（默认无限——服务 hang 时线程永久阻塞）
    let client = Client::builder().timeout(std::time::Duration::from_secs(30)).build().expect("http client");
    let resp = client
        .post(format!("{}/api/auth/login", base_url))
        .json(&serde_json::json!({ "username": username, "password": password, "remember": true }))
        .send()
        .await
        .map_err(|e| format!("请求失败：{}", e))?;
    let json: serde_json::Value = resp
        .json()
        .await
        .map_err(|e| format!("响应解析失败：{}", e))?;
    if json["code"].as_str() != Some("ok") {
        let msg = json["message"].as_str().unwrap_or("登录被拒绝");
        return Err(msg.to_string());
    }
    let access = json["data"]["access"].as_str().unwrap_or_default().to_string();
    let refresh = json["data"]["refresh"].as_str().unwrap_or_default().to_string();
    Ok((access, refresh))
}

/// 静默续期：refresh 令牌换新 token 对（轮换式——旧 refresh 失效，返回新对）。
pub async fn refresh_session(base_url: &str, refresh_token: &str) -> Result<(String, String), String> {
    // 自审：30s 超时（默认无限——服务 hang 时线程永久阻塞）
    let client = Client::builder().timeout(std::time::Duration::from_secs(30)).build().expect("http client");
    let resp = client
        .post(format!("{}/api/auth/refresh", base_url))
        .json(&serde_json::json!({ "refresh": refresh_token }))
        .send()
        .await
        .map_err(|e| format!("请求失败：{}", e))?;
    let json: serde_json::Value = resp
        .json()
        .await
        .map_err(|e| format!("响应解析失败：{}", e))?;
    if json["code"].as_str() != Some("ok") {
        let msg = json["message"].as_str().unwrap_or("续期被拒绝");
        return Err(msg.to_string());
    }
    let access = json["data"]["access"].as_str().unwrap_or_default().to_string();
    let refresh = json["data"]["refresh"].as_str().unwrap_or_default().to_string();
    Ok((access, refresh))
}
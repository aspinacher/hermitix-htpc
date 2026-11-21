//! 账号密码登录（hermitix-htpc-server auth-plugin，统一信封 data.access）。

use reqwest::Client;

/// 登录成功返回 access_token；失败携带服务端 message 便于界面提示。
pub async fn login(base_url: &str, username: &str, password: &str) -> Result<String, String> {
    let client = Client::new();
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

//! 扫码一键登录
//!
//! 1. 本机/PC 调 `request_pair` 得到 pair_id 并展示二维码
//! 2. 手机 App 扫码后调 `bind_pair`（同一 API，参数 pairId）
//! 3. PC 轮询 `poll_pair` 直至拿到 access_token

use reqwest::Client;

/// 请求配对，返回 (pair_id, 二维码内容)
pub async fn request_pair(base_url: &str) -> Result<String, reqwest::Error> {
    let client = Client::new();
    let resp = client
        .post(format!("{}/api/auth/pair", base_url))
        .send()
        .await?
        .error_for_status()?;
    let json: serde_json::Value = resp.json().await?;
    Ok(json["pair_id"].as_str().unwrap_or_default().to_string())
}

/// 手机端：确认绑定，返回服务端颁发的 access_token
pub async fn bind_pair(
    base_url: &str,
    pair_id: &str,
    user_id: &str,
) -> Result<Option<String>, reqwest::Error> {
    let client = Client::new();
    let resp = client
        .post(format!("{}/api/auth/pair/{}/bind", base_url, pair_id))
        .json(&serde_json::json!({ "user_id": user_id }))
        .send()
        .await?;
    let json: serde_json::Value = resp.json().await?;
    Ok(json["access_token"]
        .as_str()
        .map(|s| s.to_string()))
}

/// PC 端：轮询绑定结果。
///
/// 返回 (status, token)。status: "pending" | "bound" | "expired"
pub async fn poll_pair(
    base_url: &str,
    pair_id: &str,
) -> Result<(String, Option<String>), reqwest::Error> {
    let client = Client::new();
    let resp = client
        .get(format!("{}/api/auth/pair/{}", base_url, pair_id))
        .send()
        .await?;
    let json: serde_json::Value = resp.json().await?;
    let status = json["status"].as_str().unwrap_or("pending").to_string();
    let token = json["access_token"].as_str().map(|s| s.to_string());
    Ok((status, token))
}
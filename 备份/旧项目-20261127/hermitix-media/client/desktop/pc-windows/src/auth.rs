//! 扫码一键登录
//!
//! 1. 本机/PC 调 `request_pair` 得到 pair_id 并展示二维码
//! 2. 手机 App 扫码后调 `bind_pair`（同一 API，参数 pairId）
//! 3. PC 轮询 `poll_pair` 直至拿到 access_token

use reqwest::Client;

/// 请求配对，返回 (pair_id, 二维码内容)
pub async fn request_pair(base_url: &str) -> Result<String, reqwest::Error> {
    let client = Client::builder().no_proxy().build().expect("reqwest client init");
    let resp = client
        .post(format!("{}/api/auth/pair", base_url))
        .send()
        .await?
        .error_for_status()?;
    let json: serde_json::Value = resp.json().await?;
    // 宿主统一信封：{code, data:{pair_id,...}}（2026-11-20 无头联调实测修正，原读顶层 pair_id 恒为空）
    Ok(json["data"]["pair_id"].as_str().unwrap_or_default().to_string())
}

/// 手机端：确认绑定，返回服务端颁发的 access_token。
///
/// 宿主 auth-plugin 要求 bind 携带调用方自身的 Bearer 令牌（用 principal 识别用户），
/// 响应为统一信封 data.access（2026-11-20 对齐修正）。
#[allow(dead_code)]  // 预留
pub async fn bind_pair(
    base_url: &str,
    pair_id: &str,
    bearer_token: &str,
) -> Result<Option<String>, reqwest::Error> {
    let client = Client::builder().no_proxy().build().expect("reqwest client init");
    let resp = client
        .post(format!("{}/api/auth/pair/{}/bind", base_url, pair_id))
        .header("Authorization", format!("Bearer {}", bearer_token))
        .send()
        .await?;
    let json: serde_json::Value = resp.json().await?;
    Ok(json["data"]["access"].as_str().map(|s| s.to_string()))
}

/// PC 端：轮询绑定结果。
///
/// 返回 (status, token)。status: "pending" | "bound" | "expired"
pub async fn poll_pair(
    base_url: &str,
    pair_id: &str,
) -> Result<(String, Option<String>), reqwest::Error> {
    let client = Client::builder().no_proxy().build().expect("reqwest client init");
    let resp = client
        .get(format!("{}/api/auth/pair/{}", base_url, pair_id))
        .send()
        .await?;
    let json: serde_json::Value = resp.json().await?;
    // 宿主统一信封：data.status / data.access（原读顶层恒 pending）
    let data = &json["data"];
    let status = data["status"].as_str().unwrap_or("pending").to_string();
    let token = data["access"].as_str().map(|s| s.to_string());
    Ok((status, token))
}

/// 账号密码登录（合并后端 /api/auth/login，统一信封 data.access）。
///
/// 返回 access_token；失败时携带服务端 message 便于界面提示。
pub async fn login(
    base_url: &str,
    username: &str,
    password: &str,
) -> Result<String, String> {
    let client = Client::builder().no_proxy().build().expect("reqwest client init");
    let resp = client
        .post(format!("{}/api/auth/login", base_url))
        .json(&serde_json::json!({ "username": username, "password": password }))
        .send()
        .await
        .map_err(|e| {
            if e.is_connect() {
                "无法连接服务端：请检查地址是否正确、服务端是否已启动".to_string()
            } else if e.is_timeout() {
                "连接超时：请检查网络后重试".to_string()
            } else {
                format!("网络请求失败：{}", e)
            }
        })?;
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

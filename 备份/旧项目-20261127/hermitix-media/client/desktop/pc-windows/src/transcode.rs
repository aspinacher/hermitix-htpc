//! 转码任务提交与进度轮询（对应服务端 POST /api/transcode、GET /api/transcode/{taskId}）。

use reqwest::Client;
use serde::Deserialize;

/// 服务端 TranscodeTask（camelCase JSON）
#[derive(Debug, Clone, Deserialize)]
#[allow(dead_code)] // 服务端模型全量字段（id 预留）
pub struct TranscodeTask {
    pub id: String,
    pub status: String,
    #[serde(default)]
    pub progress: i32,
    #[serde(rename = "outputKey", default)]
    pub output_key: Option<String>,
    #[serde(rename = "errorMsg", default)]
    pub error_msg: Option<String>,
}

/// 提交 faststart 转码，返回 task_id
pub async fn submit(base_url: &str, token: &str, item_id: &str) -> Result<String, reqwest::Error> {
    let client = Client::builder().no_proxy().build().expect("reqwest client init");
    let resp = client
        .post(format!("{}/api/transcode", base_url))
        .bearer_auth(token)
        .json(&serde_json::json!({ "item_id": item_id, "profile": "hls_720" }))
        .send()
        .await?
        .error_for_status()?
        .json::<serde_json::Value>()
        .await?;
    Ok(resp["task_id"].as_str().unwrap_or_default().to_string())
}

/// 查询任务状态
pub async fn status(base_url: &str, token: &str, task_id: &str) -> Result<TranscodeTask, reqwest::Error> {
    let client = Client::builder().no_proxy().build().expect("reqwest client init");
    let resp = client
        .get(format!("{}/api/transcode/{}", base_url, task_id))
        .bearer_auth(token)
        .send()
        .await?
        .error_for_status()?;
    Ok(resp.json::<TranscodeTask>().await?)
}

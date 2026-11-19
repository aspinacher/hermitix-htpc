//! 与 Hermit Media 服务端的 HTTP 客户端

use reqwest::Client;
use serde::Deserialize;

/// `POST /api/media/{id}/play` 的响应
#[derive(Debug, Deserialize)]
pub struct PlayResponse {
    pub url: String,
    pub proxy_url: String,
    #[serde(default)]
    pub expires_at: Option<String>,
}

/// `POST /api/auth/pair` 的响应
#[derive(Debug, Deserialize)]
pub struct PairResponse {
    pub pair_id: String,
    #[serde(default)]
    pub qr_code_data: Option<String>,
}

pub struct ApiClient {
    pub base_url: String,
    pub client: Client,
    pub token: Option<String>,
}

impl ApiClient {
    pub fn new(base_url: String) -> Self {
        Self {
            base_url,
            client: Client::new(),
            token: None,
        }
    }

    pub fn set_token(&mut self, token: String) {
        self.token = Some(token);
    }

    /// GET /api/discover
    pub async fn discover(&self) -> Result<String, reqwest::Error> {
        let resp = self
            .client
            .get(format!("{}/api/discover", self.base_url))
            .send()
            .await?;
        Ok(resp.text().await?)
    }

    /// POST /api/media/{id}/play —— 拿到预签名直链与服务端代理地址
    pub async fn get_play_url(&self, media_id: &str) -> Result<PlayResponse, reqwest::Error> {
        let req = self.client.post(format!(
            "{}/api/media/{}/play",
            self.base_url, media_id
        ));
        let req = match &self.token {
            Some(t) => req.bearer_auth(t),
            None => req,
        };
        req.send()
            .await?
            .error_for_status()?
            .json::<PlayResponse>()
            .await
    }


    /// POST /api/playback/record —— 上报续播位置（upsert：同一 user+item 只更新不重复插入）
    ///
    /// 与 TV 端、Web 播放页行为对齐：退出播放时上报最后位置。
    pub async fn record_playback(
        &self,
        media_id: &str,
        position_seconds: i64,
        duration_seconds: Option<i64>,
    ) -> Result<(), String> {
        let mut body = serde_json::json!({
            "item_id": media_id,
            "position_seconds": position_seconds,
        });
        if let Some(d) = duration_seconds {
            body["duration_seconds"] = serde_json::json!(d);
        }
        let req = self
            .client
            .post(format!("{}/api/playback/record", self.base_url))
            .json(&body);
        let req = match &self.token {
            Some(t) => req.bearer_auth(t),
            None => req,
        };
        req.send()
            .await
            .map_err(|e| e.to_string())?
            .error_for_status()
            .map_err(|e| e.to_string())?;
        Ok(())
    }
    /// GET /api/health
    pub async fn health(&self) -> Result<String, reqwest::Error> {
        let resp = self
            .client
            .get(format!("{}/api/health", self.base_url))
            .send()
            .await?;
        Ok(resp.text().await?)
    }
}
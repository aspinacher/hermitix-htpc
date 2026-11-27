//! 与 Hermit Media 服务端的 HTTP 客户端

use reqwest::Client;
use serde::Deserialize;

/// `POST /api/media/{id}/play` 的响应
#[derive(Debug, Deserialize)]
pub struct PlayResponse {
    pub url: String,
    pub proxy_url: String,
    #[serde(default)]
#[allow(dead_code)]
    pub expires_at: Option<String>,
    /// SE-9 打磨：服务端存在 DONE 转码任务时 true，proxy_url 为 HLS 代理流（需带 Authorization 播放）
    #[serde(default)]
    pub transcode_available: bool,
}

/// `POST /api/auth/pair` 的响应
#[allow(dead_code)]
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
    pub async fn get_play_url(&self, media_id: &str) -> Result<PlayResponse, String> {
        let req = self.client.post(format!(
            "{}/api/media/{}/play",
            self.base_url, media_id
        ));
        let req = match &self.token {
            Some(t) => req.bearer_auth(t),
            None => req,
        };
        let resp = req.send().await.map_err(|e| e.to_string())?;
        if !resp.status().is_success() {
            return Err(crate::api_client::error_message(resp).await);
        }
        let play: PlayResponse = resp.json().await.map_err(|e| e.to_string())?;
        Ok(play)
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
        let resp = req.send().await.map_err(|e| e.to_string())?;
        crate::api_client::check_status(resp).await?;
        Ok(())
    }
    /// GET /api/health（预留）
    #[allow(dead_code)]
    pub async fn health(&self) -> Result<String, reqwest::Error> {
        let resp = self
            .client
            .get(format!("{}/api/health", self.base_url))
            .send()
            .await?;
        Ok(resp.text().await?)
    }

    /// 续播恢复：查某条目的上次播放位置（无记录返回 None）
    pub async fn get_resume_position(&self, media_id: &str) -> Result<Option<(i64, Option<i64>)>, String> {
        // 注：返回 (positionSeconds, durationSeconds)——调用方判断 pos>90% 时长重置
        let req = self.client.get(format!(
            "{}/api/playback/history?limit=50",
            self.base_url
        ));
        let req = match &self.token {
            Some(t) => req.bearer_auth(t),
            None => req,
        };
        let resp = req.send().await.map_err(|e| e.to_string())?;
        let items: Vec<serde_json::Value> = resp.json().await.map_err(|e| e.to_string())?;
        let found = items
            .iter()
            .find(|h| h.get("itemId").and_then(|v| v.as_str()) == Some(media_id))
            .map(|h| {
                let pos = h.get("positionSeconds").and_then(|v| v.as_i64());
                let dur = h.get("durationSeconds").and_then(|v| v.as_i64());
                pos.map(|p| (p, dur))
            })
            .flatten();
        Ok(found)
    }

    /// 「继续观看」数据源：播放历史全量（最近在前）
    pub async fn get_playback_history(&self) -> Result<Vec<(String, i64, Option<i64>)>, String> {
        let req = self.client.get(format!(
            "{}/api/playback/history?limit=50",
            self.base_url
        ));
        let req = match &self.token {
            Some(t) => req.bearer_auth(t),
            None => req,
        };
        let resp = req.send().await.map_err(|e| e.to_string())?;
        let items: Vec<serde_json::Value> = resp.json().await.map_err(|e| e.to_string())?;
        Ok(items
            .iter()
            .filter_map(|h| {
                let id = h.get("itemId").and_then(|v| v.as_str())?.to_string();
                let pos = h.get("positionSeconds").and_then(|v| v.as_i64())?;
                let dur = h.get("durationSeconds").and_then(|v| v.as_i64());
                Some((id, pos, dur))
            })
            .collect())
    }
    /// 删除媒体（purge_object=true：同时删源文件与转码产物）
    pub async fn delete_media(&self, media_id: &str) -> Result<(), String> {
        let req = self
            .client
            .delete(format!(
                "{}/api/media/{}?purge_object=true",
                self.base_url, media_id
            ));
        let req = match &self.token {
            Some(t) => req.bearer_auth(t),
            None => req,
        };
        let resp = req.send().await.map_err(|e| e.to_string())?;
        crate::api_client::check_status(resp).await?;
        Ok(())
    }

    /// PUT /api/media/{id} —— 改标题（分类归属由 assign_category 负责；服务端局部更新语义）
    pub async fn rename_media(&self, media_id: &str, title: &str) -> Result<(), String> {
        let req = self
            .client
            .put(format!("{}/api/media/{}", self.base_url, media_id))
            .json(&serde_json::json!({ "title": title }));
        let req = match &self.token {
            Some(t) => req.bearer_auth(t),
            None => req,
        };
        let resp = req.send().await.map_err(|e| e.to_string())?;
        crate::api_client::check_status(resp).await
    }

    /// EN/CL-2：POST /api/media/upload —— raw body 中转上传（服务端负责入库与登记）
    pub async fn upload(
        &self,
        object_key: &str,
        title: &str,
        content_type: &str,
        bytes: Vec<u8>,
    ) -> Result<String, String> {
        let url = format!(
            "{}/api/media/upload?object_key={}&title={}&content_type={}",
            self.base_url,
            urlencode(object_key),
            urlencode(title),
            urlencode(content_type)
        );
        let mut req = self
            .client
            .post(&url)
            .header("Content-Type", "application/octet-stream")
            .body(bytes);
        if let Some(t) = &self.token {
            req = req.bearer_auth(t);
        }
        let resp = req.send().await.map_err(|e| format!("请求失败：{}", e))?;
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        if !status.is_success() {
            return Err(format!("HTTP {}: {}", status.as_u16(), text));
        }
        // 201 返回新建条目（含 id）：供调用方在分类视图下自动归档
        let id = serde_json::from_str::<serde_json::Value>(&text)
            .ok()
            .and_then(|v| v.get("id").and_then(|i| i.as_str()).map(|s| s.to_string()))
            .unwrap_or_default();
        Ok(id)
    }
}

/// 提取服务端错误信封的可读 message（{code,message}；解析失败回退原始文本/HTTP 状态）
pub(crate) async fn error_message(resp: reqwest::Response) -> String {
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    let msg = serde_json::from_str::<serde_json::Value>(&text)
        .ok()
        .and_then(|v| v.get("message").and_then(|m| m.as_str()).map(|s| s.to_string()))
        .filter(|s| !s.is_empty());
    match msg {
        Some(m) => m,
        None if text.is_empty() => format!("HTTP {}", status.as_u16()),
        None => text,
    }
}

/// 非成功状态 → Err(可读 message)；成功 → Ok(())
pub(crate) async fn check_status(resp: reqwest::Response) -> Result<(), String> {
    if resp.status().is_success() {
        return Ok(());
    }
    Err(error_message(resp).await)
}

/// Rust 无 encodeURIComponent：按字节做 %XX（字母数字与 -_.~ 直通）
fn urlencode(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 2);
    for b in s.as_bytes() {
        let c = *b as char;
        if c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.' || c == '~' {
            out.push(c);
        } else {
            out.push_str(&format!("%{:02X}", b));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::urlencode;

    #[test]
    fn urlencode_passthrough_safe_ascii() {
        // '/' 不在安全集内（按 RFC 3986 编码为 %2F）——服务端解码后才是 media/ 前缀
        assert_eq!(urlencode("media/1-abc_123.mp4"), "media%2F1-abc_123.mp4");
    }

    #[test]
    fn urlencode_encodes_space_cjk_and_reserved() {
        assert_eq!(urlencode("电影 猫"), "%E7%94%B5%E5%BD%B1%20%E7%8C%AB");
        assert_eq!(urlencode("a&b=c#d"), "a%26b%3Dc%23d");
        assert_eq!(urlencode("a+b"), "a%2Bb");
    }
}

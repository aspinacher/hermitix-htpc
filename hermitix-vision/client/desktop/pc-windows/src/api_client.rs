//! vision-plugin HTTP 客户端（统一信封 code/data/message；对齐 hermitix-vision/docs/02 §3）。

use reqwest::Client;
use serde::Deserialize;

/// 照片（时间线行；字段与服务端 vision_photo 映射一致）
#[derive(Debug, Clone, Deserialize)]
pub struct Photo {
    pub id: String,
    pub object_key: String,
    #[serde(default)]
    pub file_size: Option<i64>,
    #[serde(default)]
    pub width: Option<i32>,
    #[serde(default)]
    pub height: Option<i32>,
    #[serde(default)]
    pub format: Option<String>,
    #[serde(default)]
    pub taken_at: Option<String>,
    #[serde(default)]
    pub created_at: Option<String>,
}

/// 分类（vision_category + photo_count 聚合）
#[derive(Debug, Clone, Deserialize)]
pub struct Category {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default)]
    pub photo_count: i64,
}

#[derive(Clone)]
pub struct ApiClient {
    base: String,
    token: String,
    http: Client,
}

impl ApiClient {
    pub fn new(base: &str, token: &str) -> Self {
        Self {
            base: base.trim_end_matches('/').to_string(),
            token: token.to_string(),
            http: Client::new(),
        }
    }

    async fn get(&self, path: &str) -> Result<serde_json::Value, String> {
        let resp = self
            .http
            .get(format!("{}{}", self.base, path))
            .header("Authorization", format!("Bearer {}", self.token))
            .send()
            .await
            .map_err(|e| format!("请求失败：{}", e))?;
        let json: serde_json::Value = resp
            .json()
            .await
            .map_err(|e| format!("响应解析失败：{}", e))?;
        if json["code"].as_str() != Some("ok") {
            return Err(
                json["message"].as_str().unwrap_or("请求被拒绝").to_string()
            );
        }
        Ok(json["data"].clone())
    }

    /// 有照片的日期清单（时间线分组头）
    pub async fn dates(&self) -> Result<Vec<String>, String> {
        let data = self.get("/api/vision/dates").await?;
        Ok(data
            .as_array()
            .map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect())
            .unwrap_or_default())
    }

    /// 时间线（默认取最近 limit 张）
    pub async fn timeline(&self, limit: u32) -> Result<Vec<Photo>, String> {
        let data = self
            .get(&format!("/api/vision/photos?limit={}", limit))
            .await?;
        Ok(serde_json::from_value(data["items"].clone()).unwrap_or_default())
    }

    /// 分类列表（含计数）
    pub async fn categories(&self) -> Result<Vec<Category>, String> {
        let data = self.get("/api/vision/categories").await?;
        Ok(serde_json::from_value(data).unwrap_or_default())
    }
}

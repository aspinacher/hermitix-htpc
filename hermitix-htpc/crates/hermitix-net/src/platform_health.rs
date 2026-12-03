//! 平台级 `/health` 探测（2026-12-04 设置页「存储与媒体源」区数据源）：
//! 服务端 HealthAggregator 聚合 16 插件的 checks 段（各域 S3 后端端点、
//! 条目数、storageDegraded 均在此透出），客户端经本原语读真实值。
//!
//! 契约要点：
//! 1. `/health` 为**平台公开端点**（无 guard；实测不带头亦返回 200 Host 信封），
//!    故不经登录会话 Tokens——存储状态展示不需要账号，仅需可达 base_url；
//! 2. 信封属 Host（net `envelope_for_path`：非 /api/media 前缀路径一律 Host），
//!    走标准 ApiClient 通道（限流/重试/信封解析复用，不建第二套 HTTP）；
//! 3. 字段口径与设置页 UI 行共用 `StorageHealthDomain`（防跨层漂移单测）。

use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::client::ApiClient;
use crate::limiter::{DomainLimiter, Queue};
use crate::token_store::TokenStore;

/// `/health` 完整快照（Host 信封 data 段镜像）。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PlatformHealth {
    pub status: String,
    #[serde(default)]
    pub liveness: Option<String>,
    #[serde(default)]
    pub readiness: Option<String>,
    #[serde(default)]
    pub plugins: Vec<PlatformPluginState>,
    #[serde(default)]
    pub checks: std::collections::BTreeMap<String, PlatformCheck>,
}

/// 插件运行态（state=STARTED 等；id 含版本由 UI 自行裁剪）。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PlatformPluginState {
    pub id: String,
    #[serde(default)]
    pub version: Option<String>,
    pub state: String,
}

/// 单插件检查项（metrics 里的存储键由各域 HealthCheck 声明）。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PlatformCheck {
    pub state: String,
    #[serde(default)]
    pub detail: Option<String>,
    #[serde(default)]
    pub metrics: std::collections::BTreeMap<String, serde_json::Value>,
}

impl PlatformHealth {
    /// 是否就绪（status/liveness/readiness 三值口径；部分缺失不判 false——
    /// 老版本服务端只发 status，UI 侧体现为「未知」而非「未就绪」）。
    pub fn is_up(&self) -> bool {
        self.status == "UP"
    }

    /// 降级域清单（check.state != UP）。
    pub fn degraded_domains(&self) -> Vec<String> {
        self.checks
            .iter()
            .filter(|(_, check)| check.state != "UP")
            .map(|(id, _)| id.clone())
            .collect()
    }
}

/// 探测执行器：/health 一次往返，返回结构化快照（错误携人类可读文案）。
pub async fn probe(base_url: &str) -> Result<PlatformHealth, String> {
    let url = url::Url::parse(base_url)
        .map_err(|_| format!("服务端地址无法解析：{base_url}（请先在设置页修正）"))?;
    let tokens = Arc::new(TokenStore::new());
    let limiter = Arc::new(DomainLimiter::new());
    let client = ApiClient::new(url, tokens, limiter);
    let opts = crate::client::RequestOpts::new(
        reqwest::Method::GET,
        "/health".to_string(),
        Queue::Heartbeat,
    )
    .auth(crate::client::AuthMode::None);
    let data = client
        .request(opts)
        .await
        .map_err(|error| format!("读取服务端健康状态失败：{error:?}"))?;
    serde_json::from_value(data).map_err(|error| format!("健康状态解析失败：{error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_full_health_snapshot() {
        let raw = r#"{
            "status": "UP",
            "liveness": "UP",
            "readiness": "UP",
            "plugins": [
                {"id": "media-plugin", "version": "0.1.0", "state": "STARTED"}
            ],
            "checks": {
                "media": {
                    "state": "UP",
                    "detail": "media ok",
                    "metrics": {
                        "storageEndpoint": "http://rustfs:9000",
                        "storageDegraded": false,
                        "videos": 0
                    }
                }
            }
        }"#;
        let health: PlatformHealth = serde_json::from_str(raw).expect("应可解析");
        assert!(health.is_up());
        assert_eq!(health.plugins.len(), 1);
        assert_eq!(health.plugins[0].id, "media-plugin");
        assert!(health.degraded_domains().is_empty());
        let media = &health.checks["media"];
        assert_eq!(media.state, "UP");
        assert_eq!(media.detail.as_deref(), Some("media ok"));
        assert_eq!(
            media.metrics["storageEndpoint"].as_str(),
            Some("http://rustfs:9000")
        );
        assert_eq!(media.metrics["storageDegraded"].as_bool(), Some(false));
    }

    #[test]
    fn legacy_snapshot_without_liveness_readiness_parses_and_is_up() {
        let raw =
            r#"{"status":"UP","checks":{"cache":{"state":"UP","metrics":{"available":true}}}}"#;
        let health: PlatformHealth = serde_json::from_str(raw).expect("老契约应可解析");
        assert!(health.is_up());
        assert!(health.liveness.is_none() && health.readiness.is_none());
        assert_eq!(health.checks["cache"].state, "UP");
    }

    #[test]
    fn degraded_domain_is_reported() {
        let raw = r#"{"status":"UP","checks":{"book":{"state":"DOWN","metrics":{}}}}"#;
        let health: PlatformHealth = serde_json::from_str(raw).expect("应可解析");
        assert_eq!(health.degraded_domains(), vec!["book".to_string()]);
    }

    #[test]
    fn down_status_is_not_up() {
        let raw = r#"{"status":"DOWN","checks":{}}"#;
        let health: PlatformHealth = serde_json::from_str(raw).expect("应可解析");
        assert!(!health.is_up());
    }
}

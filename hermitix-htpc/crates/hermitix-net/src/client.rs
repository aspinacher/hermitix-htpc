//! ApiClient 执行器（04 §6.1/§6.2：URL 拼装 → 鉴权注入 → 限流队列 → 双信封
//! 解析 → 401 单飞 → 重试一次）。
//!
//! 铁律（xtask conflicts grep 门禁）：域 crate 禁直接 import reqwest，
//! 一切经各域 `api.rs` 门面调 `ApiClient::request`。本文件是 hermitix-net
//! 对外的唯一 HTTP 出口。

use std::sync::Arc;
use std::time::{Duration, Instant};

use reqwest::{Method, Response};
use serde_json::Value;
use tokio::sync::Mutex;
use url::Url;

use crate::error::{classify_code, classify_status, parse_retry_after, with_context, NetError};
use crate::limiter::{DomainLimiter, Queue};
use crate::token_store::TokenStore;

/// 双信封模式（04 §2.1）：**按域配置**——media（含 /api/discover）Raw 平铺，
/// 其余 Host 宿主信封。逐端点例外（VISION-05 裸字节）走 download/代理路径，
/// 不参与 JSON 信封解析。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Envelope {
    Host,
    Raw,
}

/// 路径 → 信封模式（域配置唯一定义处；契约盘点逐端点响应形态的运行时投影）。
pub fn envelope_for_path(path: &str) -> Envelope {
    if path.starts_with("/api/media") || path == "/api/discover" {
        Envelope::Raw
    } else {
        Envelope::Host
    }
}

/// 鉴权注入形态（04 §2.5 头规范）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AuthMode {
    /// `Authorization: Bearer <access>`（默认）。
    #[default]
    Bearer,
    /// `?token=<access>`（仅 mpv 等无法带头的直链场景拼 proxy_url）。
    QueryToken,
    /// 公开端点（login/pair/refresh 等）。
    None,
}

/// 请求七字段（04 §6.1）。
#[derive(Debug, Clone)]
pub struct RequestOpts {
    pub method: Method,
    /// 以 `/` 开头的路径（如 `/api/auth/login`）。
    pub path: String,
    pub body: Option<Value>,
    pub auth: AuthMode,
    pub idempotency_key: Option<String>,
    /// true=流式：禁 total 超时、跳过信封解析，返回原始 `Response`。
    pub stream: bool,
    pub queue: Queue,
}

impl RequestOpts {
    pub fn new(method: Method, path: impl Into<String>, queue: Queue) -> Self {
        RequestOpts {
            method,
            path: path.into(),
            body: None,
            auth: AuthMode::Bearer,
            idempotency_key: None,
            stream: false,
            queue,
        }
    }

    pub fn body(mut self, body: Value) -> Self {
        self.body = Some(body);
        self
    }

    pub fn auth(mut self, auth: AuthMode) -> Self {
        self.auth = auth;
        self
    }

    pub fn stream(mut self, stream: bool) -> Self {
        self.stream = stream;
        self
    }

    /// 写操作幂等键（=batch_id 或域内幂等键，04 §2.5）。
    pub fn idempotency_key(mut self, key: impl Into<String>) -> Self {
        self.idempotency_key = Some(key.into());
        self
    }
}

/// net HTTP 客户端（`Arc` 共享；进程内每 Profile 一份）。
pub struct ApiClient {
    http: reqwest::Client,
    base_url: Url,
    tokens: Arc<TokenStore>,
    limiter: Arc<DomainLimiter>,
    /// 401 单飞互斥（§6.2：并发 401 全部 await 同一次 refresh）。
    refresh_mutex: Mutex<()>,
}

/// 单次发送结果：信封解析后的 data（Host）或平铺实体（Raw）。
#[derive(Debug)]
pub struct Replied {
    pub status: u16,
    pub envelope: Envelope,
    pub data: Value,
}

impl ApiClient {
    /// 超时口径（04 §2.4）：connect 5s；非流式 total 40s；流式 read 空闲 60s、
    /// total 放宽到 1h（近似「无 total」，播放/大下载由下载引擎自管预算）。
    pub fn new(base_url: Url, tokens: Arc<TokenStore>, limiter: Arc<DomainLimiter>) -> Self {
        let http = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(5))
            .timeout(Duration::from_secs(40))
            .read_timeout(Duration::from_secs(60))
            .build()
            .expect("reqwest client 构造失败（TLS 后端缺失？）");
        ApiClient {
            http,
            base_url,
            tokens,
            limiter,
            refresh_mutex: Mutex::new(()),
        }
    }

    pub fn base_url(&self) -> &Url {
        &self.base_url
    }

    pub fn tokens(&self) -> Arc<TokenStore> {
        Arc::clone(&self.tokens)
    }

    /// 标准请求：限流 → 发送 → 双信封解析 → 401 单飞 → 重试一次（§6.1/§6.2）。
    pub async fn request(&self, opts: RequestOpts) -> Result<Value, NetError> {
        if opts.stream {
            return Err(NetError::Validation("stream 请求走 request_stream".into()));
        }
        let envelope = envelope_for_path(&opts.path);
        let original_access = self.tokens.snapshot().await.access.clone();
        let first = self.send_once(&opts, envelope).await;
        match first {
            Ok(data) => Ok(data),
            Err(e) if e.triggers_refresh() && !is_auth_endpoint(&opts.path) => {
                // 单飞刷新：拿锁 → 双重检查 → 刷新 → 原请求重试一次。
                match self.refresh_single_flight(&original_access).await {
                    Ok(()) => self.send_once(&opts, envelope).await,
                    Err(refresh_err) => Err(refresh_err),
                }
            }
            Err(e) => Err(e),
        }
    }

    /// 流式请求（播放/下载直链）：禁 total 超时，返回原始 Response 由调用方读流。
    pub async fn request_stream(&self, opts: RequestOpts) -> Result<Response, NetError> {
        let started = Instant::now();
        let url = self.build_url(&opts).await?;
        let _permit = self
            .limiter
            .acquire(opts.queue, Duration::from_millis(500))
            .await?;
        let mut req = self.http.request(opts.method.clone(), url);
        req = self.inject_auth(req, &opts).await;
        let resp = req
            .timeout(Duration::from_secs(3600))
            .send()
            .await
            .map_err(map_send_error)?;
        tracing::debug!(
            method = %opts.method,
            path = %opts.path,
            status = resp.status().as_u16(),
            elapsed_ms = started.elapsed().as_millis() as u64,
            queue = ?opts.queue,
            stream = true,
            "net stream 已建立"
        );
        Ok(resp)
    }

    /// 单次发送（无 401 重试）；401 语义由请求主流程处理。
    async fn send_once(&self, opts: &RequestOpts, envelope: Envelope) -> Result<Value, NetError> {
        let started = Instant::now();
        let request_id = uuid::Uuid::new_v4().to_string();
        let _permit = self
            .limiter
            .acquire(opts.queue, Duration::from_millis(500))
            .await?;
        let url = self.build_url(opts).await?;
        let mut req = self.http.request(opts.method.clone(), url);
        req = self.inject_auth(req, opts).await;
        if let Some(body) = &opts.body {
            req = req.json(body);
        }
        if let Some(key) = &opts.idempotency_key {
            req = req.header("Idempotency-Key", key);
        }
        let resp = req.send().await.map_err(map_send_error)?;
        let status = resp.status().as_u16();
        let retry_after = parse_retry_after(resp.headers());
        let bytes = resp.bytes().await.map_err(map_send_error)?;
        let elapsed_ms = started.elapsed().as_millis() as u64;

        let result = match envelope {
            Envelope::Host => parse_host_envelope(status, &bytes, retry_after),
            Envelope::Raw => parse_raw_envelope(status, &bytes, retry_after),
        };
        match &result {
            Ok(_) => tracing::debug!(
                request_id = %request_id,
                method = %opts.method,
                path = %opts.path,
                status,
                elapsed_ms,
                queue = ?opts.queue,
                "net 请求成功"
            ),
            Err(e) => tracing::warn!(
                request_id = %request_id,
                method = %opts.method,
                path = %opts.path,
                status,
                elapsed_ms,
                queue = ?opts.queue,
                error = %e,
                trace_id = extract_trace_id(&bytes).unwrap_or_default(),
                "net 请求失败"
            ),
        }
        result
    }

    /// URL 拼装：base.join(path)，QueryToken 模式拼 `?token=`（04 §2.5）。
    async fn build_url(&self, opts: &RequestOpts) -> Result<Url, NetError> {
        let mut url = self
            .base_url
            .join(&opts.path)
            .map_err(|_| NetError::Validation(format!("路径非法: {}", opts.path)))?;
        if opts.auth == AuthMode::QueryToken {
            let access = self.tokens.snapshot().await.access.clone();
            if let Some(token) = access {
                url.query_pairs_mut().append_pair("token", &token);
            }
        }
        Ok(url)
    }

    async fn inject_auth(
        &self,
        mut req: reqwest::RequestBuilder,
        opts: &RequestOpts,
    ) -> reqwest::RequestBuilder {
        if opts.auth == AuthMode::Bearer {
            if let Some(access) = &self.tokens.snapshot().await.access {
                req = req.bearer_auth(access);
            }
        }
        req
    }

    /// 401 单飞刷新（§6.2）：拿锁 → 快照比对（他人已续期→直接放行）→
    /// POST /api/auth/refresh（Auth 队列，禁递归 401 重试）→ 回填/清栈。
    async fn refresh_single_flight(
        &self,
        original_access: &Option<String>,
    ) -> Result<(), NetError> {
        let _guard = self.refresh_mutex.lock().await;
        if self
            .tokens
            .access_changed_since(&snapshot_with(original_access))
            .await
        {
            return Ok(());
        }
        let refresh_token = match &self.tokens.snapshot().await.refresh {
            Some(r) => r.clone(),
            None => {
                self.tokens.clear_session_keep_remember().await;
                return Err(NetError::RefreshFailed);
            }
        };
        let opts = RequestOpts::new(Method::POST, "/api/auth/refresh", Queue::Auth)
            .auth(AuthMode::None)
            .body(serde_json::json!({ "refresh": refresh_token }));
        let envelope = Envelope::Host;
        let data = match self.send_once(&opts, envelope).await {
            Ok(d) => d,
            Err(_) => {
                // 刷新端点本身失败（401=refresh 已轮换失效/网络错）：清 access/refresh
                // 保留 remember，登出由上层监听 RefreshFailed 广播 DomainEvent（§6.2）。
                self.tokens.clear_session_keep_remember().await;
                return Err(NetError::RefreshFailed);
            }
        };
        // 成功：轮换式回填（新 refresh 即时生效）。
        let access = data
            .get("access")
            .and_then(|v| v.as_str())
            .ok_or(NetError::Decode)?
            .to_string();
        let refresh = data
            .get("refresh")
            .and_then(|v| v.as_str())
            .map(std::string::ToString::to_string);
        let expires_in = data
            .get("expires_in")
            .and_then(|v| v.as_i64())
            .unwrap_or(1800);
        self.tokens.apply(access, refresh, expires_in, None).await;
        Ok(())
    }
}

/// 旧 access 快照（双重检查比对用）。
fn snapshot_with(access: &Option<String>) -> crate::token_store::TokenSnapshot {
    crate::token_store::TokenSnapshot {
        access: access.clone(),
        ..Default::default()
    }
}

fn is_auth_endpoint(path: &str) -> bool {
    path.starts_with("/api/auth/")
}

fn map_send_error(e: reqwest::Error) -> NetError {
    if e.is_timeout() {
        NetError::Timeout
    } else if e.is_connect() {
        NetError::Unreachable
    } else if e.is_decode() {
        NetError::Decode
    } else {
        NetError::Unreachable
    }
}

/// Host 信封解析纯函数（04 §2.1）：成功 `code=="ok"` 取 data；失败按大写错误码分类；
/// 非信封体（网关 HTML/空响应）=**非 JSON 解析失败**（§2.2 无 status 行文案口径）。
pub fn parse_host_envelope(
    status: u16,
    bytes: &[u8],
    retry_after: Option<u64>,
) -> Result<Value, NetError> {
    let v: Value = match serde_json::from_slice(bytes) {
        Ok(v) => v,
        Err(_) => {
            let mut err = classify_status(status);
            err = apply_rate_after(err, retry_after);
            return Err(err);
        }
    };
    let code = v.get("code").and_then(|c| c.as_str()).unwrap_or("");
    if code == "ok" {
        return Ok(v.get("data").cloned().unwrap_or(Value::Null));
    }
    // 双路 401：HTTP 401 或 code=="UNAUTHORIZED"（§2.3）。
    if status == 401 || code.eq_ignore_ascii_case("UNAUTHORIZED") {
        return Err(NetError::Unauthorized);
    }
    let message = v.get("message").and_then(|m| m.as_str()).unwrap_or("");
    let trace_id = v.get("traceId").and_then(|t| t.as_str());
    if code.is_empty() {
        // 非信封体（网关 HTML/空响应）按状态兜底。
        let mut err = classify_status(status);
        err = apply_rate_after(err, retry_after);
        return Err(err);
    }
    let err = classify_code(code);
    let err = apply_rate_after(err, retry_after);
    Err(with_context(err, message, trace_id))
}

/// Raw 平铺解析纯函数（04 §2.1）：2xx 实体直出顶层；失败 `{code,message}` 小写下划线。
pub fn parse_raw_envelope(
    status: u16,
    bytes: &[u8],
    retry_after: Option<u64>,
) -> Result<Value, NetError> {
    if (200..300).contains(&status) {
        return serde_json::from_slice(bytes).map_err(|_| NetError::Decode);
    }
    if status == 401 {
        return Err(NetError::Unauthorized);
    }
    let v: Value = serde_json::from_slice(bytes).unwrap_or(Value::Null);
    let code = v.get("code").and_then(|c| c.as_str()).unwrap_or("");
    let message = v.get("message").and_then(|m| m.as_str()).unwrap_or("");
    if code.is_empty() {
        let mut err = classify_status(status);
        err = apply_rate_after(err, retry_after);
        return Err(err);
    }
    let err = apply_rate_after(classify_code(code), retry_after);
    Err(with_context(err, message, None))
}

fn apply_rate_after(err: NetError, retry_after: Option<u64>) -> NetError {
    match err {
        NetError::RateLimited { retry_after: None } => NetError::RateLimited { retry_after },
        other => other,
    }
}

/// 失败体 traceId 提取（日志双键：request_id 客户端侧 + traceId 服务端侧）。
pub fn extract_trace_id(bytes: &[u8]) -> Option<String> {
    let v: Value = serde_json::from_slice(bytes).ok()?;
    v.get("traceId")
        .and_then(|t| t.as_str())
        .map(std::string::ToString::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn envelope_routing_by_domain() {
        assert_eq!(envelope_for_path("/api/media/items"), Envelope::Raw);
        assert_eq!(envelope_for_path("/api/discover"), Envelope::Raw);
        assert_eq!(envelope_for_path("/api/auth/login"), Envelope::Host);
        assert_eq!(envelope_for_path("/api/vision/photos"), Envelope::Host);
        assert_eq!(envelope_for_path("/api/lobby/games"), Envelope::Host);
    }

    #[test]
    fn host_success_takes_data() {
        let body = br#"{"code":"ok","message":"","traceId":"t1","data":{"page":1,"items":[]}}"#;
        let v = parse_host_envelope(200, body, None).unwrap();
        assert_eq!(v["page"], 1);
    }

    #[test]
    fn host_failure_maps_code() {
        let body = br#"{"code":"FORBIDDEN","message":"denied","data":null,"traceId":"t2"}"#;
        let e = parse_host_envelope(403, body, None).unwrap_err();
        assert_eq!(e, NetError::Forbidden);
    }

    #[test]
    fn host_unauthorized_dual_path() {
        // HTTP 200 但 code=UNAUTHORIZED（vision 路径）也判 401。
        let body = br#"{"code":"UNAUTHORIZED","message":"expired","traceId":"t3"}"#;
        let e = parse_host_envelope(200, body, None).unwrap_err();
        assert_eq!(e, NetError::Unauthorized);
        let e2 = parse_host_envelope(401, body, None).unwrap_err();
        assert_eq!(e2, NetError::Unauthorized);
    }

    #[test]
    fn raw_success_flat_and_failure_mapped() {
        let ok = br#"{"page":1,"size":50,"total":2,"items":[{"id":"m_1"}]}"#;
        let v = parse_raw_envelope(200, ok, None).unwrap();
        assert_eq!(v["items"][0]["id"], "m_1");
        let bad = br#"{"code":"not_found","message":"media not found"}"#;
        let e = parse_raw_envelope(404, bad, None).unwrap_err();
        assert_eq!(e, NetError::NotFound);
        let e401 = parse_raw_envelope(401, b"{}", None).unwrap_err();
        assert_eq!(e401, NetError::Unauthorized);
    }

    #[test]
    fn rate_limited_reads_retry_after() {
        let body = br#"{"code":"RATE_LIMITED","message":"slow down","traceId":"t4"}"#;
        let e = parse_host_envelope(429, body, Some(9)).unwrap_err();
        assert_eq!(
            e,
            NetError::RateLimited {
                retry_after: Some(9)
            }
        );
    }

    #[test]
    fn non_json_falls_back_to_status() {
        let e = parse_host_envelope(502, b"<html>bad gateway</html>", None).unwrap_err();
        assert_eq!(e, NetError::External);
    }

    #[test]
    fn trace_id_extracted() {
        let body = br#"{"code":"INTERNAL","message":"boom","traceId":"t_9f2c"}"#;
        assert_eq!(extract_trace_id(body).as_deref(), Some("t_9f2c"));
        assert_eq!(extract_trace_id(b"not json"), None);
    }
}

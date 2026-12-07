// net client core (rule-22 split)
#[allow(unused_imports)]
use super::parse::{
    extract_trace_id, is_auth_endpoint, map_send_error, parse_host_envelope, parse_raw_envelope,
    snapshot_with,
};
#[allow(unused_imports)]
use super::types::*;
#[allow(unused_imports)]
use crate::error::{classify_code, classify_status, parse_retry_after, with_context, NetError};
#[allow(unused_imports)]
use crate::limiter::{DomainLimiter, Queue};
#[allow(unused_imports)]
use crate::token_store::TokenStore;
#[allow(unused_imports)]
use reqwest::{Method, Response};
#[allow(unused_imports)]
use serde_json::Value;
#[allow(unused_imports)]
use std::path::PathBuf;
#[allow(unused_imports)]
use std::sync::Arc;
#[allow(unused_imports)]
use std::time::{Duration, Instant};
#[allow(unused_imports)]
use tokio::sync::Mutex;
#[allow(unused_imports)]
use url::Url;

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
        match &opts.raw_body {
            // raw 优先：裸字节体走显式 Content-Type，不经 serde_json 序列化。
            Some(RawBody::Bytes {
                bytes,
                content_type,
            }) => {
                req = req
                    .header(reqwest::header::CONTENT_TYPE, content_type.as_str())
                    .body(bytes.clone());
            }
            // P1-2 文件流式体：分块读文件转发（禁整读进堆）；打开失败=本地
            // 文件不可读（Validation 不重试——重开同一路径无意义，同旧
            // upload.rs read 失败的本地失败语义）；总字节取 metadata，取不到记 0。
            Some(RawBody::File { path, content_type }) => {
                use tokio::io::AsyncReadExt;
                let (file, total) = match tokio::fs::File::open(path).await {
                    Ok(f) => {
                        let total = f.metadata().await.map(|m| m.len()).unwrap_or(0);
                        (f, total)
                    }
                    // §9 纪律：文案不带 file_path（io::Error Display 本就不含路径）。
                    Err(e) => {
                        return Err(NetError::Validation(format!("本地文件不可读: {e}")));
                    }
                };
                let progress = opts.raw_progress.clone();
                let state = (
                    file,
                    vec![0u8; RAW_STREAM_CHUNK_BYTES],
                    0u64,
                    total,
                    progress,
                    false,
                );
                let stream = futures_util::stream::unfold(
                    state,
                    |(mut file, mut buf, mut done, total, progress, mut errored)| async move {
                        if errored {
                            return None;
                        }
                        match file.read(&mut buf).await {
                            Ok(0) => None,
                            Ok(n) => {
                                done += n as u64;
                                if let Some(sink) = &progress {
                                    sink.report(done, total);
                                }
                                let chunk = buf[..n].to_vec();
                                Some((Ok(chunk), (file, buf, done, total, progress, errored)))
                            }
                            Err(e) => {
                                // 出错的流自终止：Err 仅产一帧，后续轮询回 None
                                // （http_body 错误后不应再被拉取，双保险）。
                                errored = true;
                                Some((Err(e), (file, buf, done, total, progress, errored)))
                            }
                        }
                    },
                );
                req = req
                    .header(reqwest::header::CONTENT_TYPE, content_type.as_str())
                    .body(reqwest::Body::wrap_stream(stream));
            }
            None => {
                // raw 与 JSON body 互斥（同给时 raw 已在上两分支生效，本分支不触 body）。
                if let Some(body) = &opts.body {
                    req = req.json(body);
                }
            }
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

    /// URL 拼装：base.join(path)，opts.query 追加（上传链路 query 传参），
    /// QueryToken 模式拼 `?token=`（04 §2.5，mpv proxy_url 直链）。
    /// 注意：无 query/无 token 时**不触碰 query 序列化器**——url crate 一旦
    /// 进入 query_pairs_mut 即置 query=Some("")，URL 会带尾 `?` 改变
    /// path_and_query 语义（mockito/mDNS 探测等整路径匹配场景回归）。
    pub async fn build_url(&self, opts: &RequestOpts) -> Result<Url, NetError> {
        let mut url = self
            .base_url
            .join(&opts.path)
            .map_err(|_| NetError::Validation(format!("路径非法: {}", opts.path)))?;
        let token = if opts.auth == AuthMode::QueryToken {
            self.tokens.snapshot().await.access.clone()
        } else {
            None
        };
        if !opts.query.is_empty() || token.is_some() {
            let mut pairs = url.query_pairs_mut();
            for (k, v) in &opts.query {
                pairs.append_pair(k, v);
            }
            if let Some(token) = token {
                pairs.append_pair("token", &token);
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

    /// presign 直传 PUT（04 §4.1 media upload-url 回包 `url`；S3 对象存储直传）。
    /// **不经信封/鉴权/限流**（预签 URL 自带权限与时效）；total 放宽 3600s
    /// 适配大文件。2xx=Ok；非 2xx 按状态分类（403=签名过期/无权）。
    pub async fn put_presigned(
        &self,
        url: &str,
        bytes: Vec<u8>,
        content_type: &str,
    ) -> Result<(), NetError> {
        let started = Instant::now();
        let parsed: Url = url
            .parse()
            .map_err(|_| NetError::Validation(format!("presign URL 非法: {url}")))?;
        let resp = self
            .http
            .request(Method::PUT, parsed)
            .header(reqwest::header::CONTENT_TYPE, content_type)
            .body(bytes)
            .timeout(Duration::from_secs(3600))
            .send()
            .await
            .map_err(map_send_error)?;
        let status = resp.status().as_u16();
        // 排空响应体保连接复用（S3 回包体无业务语义）。
        drop(resp.bytes().await.map_err(map_send_error)?);
        let elapsed_ms = started.elapsed().as_millis() as u64;
        if (200..300).contains(&status) {
            tracing::debug!(status, elapsed_ms, "net presign PUT 成功");
            Ok(())
        } else {
            tracing::warn!(status, elapsed_ms, "net presign PUT 失败");
            Err(classify_status(status))
        }
    }
}

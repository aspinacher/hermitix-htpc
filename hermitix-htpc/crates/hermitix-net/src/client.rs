//! ApiClient 执行器（04 §6.1/§6.2：URL 拼装 → 鉴权注入 → 限流队列 → 双信封
//! 解析 → 401 单飞 → 重试一次）。
//!
//! 铁律（xtask conflicts grep 门禁）：域 crate 禁直接 import reqwest，
//! 一切经各域 `api.rs` 门面调 `ApiClient::request`。本文件是 hermitix-net
//! 对外的唯一 HTTP 出口。

use std::path::PathBuf;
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

/// 请求字段（04 §6.1 七字段 + 上传链路两扩展：query 传参与裸字节体）。
#[derive(Debug, Clone)]
pub struct RequestOpts {
    pub method: Method,
    /// 以 `/` 开头的路径（如 `/api/auth/login`）。
    pub path: String,
    pub body: Option<Value>,
    /// query 参数（上传链路 query 传参口径实测：media upload 的
    /// `object_key/title/content_type`、vision 的 `filename`、books 的
    /// `title/author/format`；URL 自动编码，QueryToken 的 `token=` 尾部追加）。
    pub query: Vec<(String, String)>,
    /// 裸字节体（Content-Type 由调用方给，如 `application/octet-stream`）：
    /// 上传链路用。与 JSON `body` 互斥——同给时 **raw 优先**（send_once 分支序）。
    /// `RawBody::File` 为流式体（P1-2 大文件上传禁整读），配 `raw_progress` 上报。
    pub raw_body: Option<RawBody>,
    /// 流式体进度回调（Bytes 体忽略；File 体按已送字节/总字节上报）。
    pub raw_progress: Option<RawProgress>,
    pub auth: AuthMode,
    pub idempotency_key: Option<String>,
    /// true=流式：禁 total 超时、跳过信封解析，返回原始 `Response`。
    pub stream: bool,
    pub queue: Queue,
}

/// 裸字节请求体（04 §2.1 逐端点例外=VISION-05 裸字节同构；media upload
/// 03/04 实测 query 传参 + raw octet-stream body，**非 multipart**）。
///
/// P1-2 内存治理（07 §3.3 整读峰值）：`File` 变体为大文件上传提供**流式体**
/// ——发送时分块读文件（`futures_util::stream::unfold` 适配，禁整读进堆）；
/// 路径可重开，401 单飞重试与整文件重传各自重新打开流，语义安全。
/// 两变体互斥（同 `raw_body`/`raw_file` builder 槽位）。
#[derive(Debug, Clone)]
pub enum RawBody {
    /// 已缓冲字节体（小 payload / 内存直产数据；重试安全）。
    Bytes {
        bytes: Vec<u8>,
        content_type: String,
    },
    /// 文件流式体（路径 + content-type；分块流转发，进度经 `raw_progress` 上报）。
    File { path: PathBuf, content_type: String },
}

/// 进度回调装箱（clippy type_complexity 收编第一层）。
type RawProgressBox = Box<dyn FnMut(u64, u64) + Send>;

/// 进度回调装箱槽（`Arc<Mutex<Box<dyn FnMut>>>`：Clone 安全 + 同步互斥）
/// ——clippy type_complexity 按项目范式以 pub type alias 收编（拆两层避 `>>>` 歧义）。
pub type RawProgressSlot = Arc<std::sync::Mutex<RawProgressBox>>;

/// 流式体进度回调槽（P1-2；`RawBody::Bytes` 体忽略——本槽无帧）。
///
/// Clone 安全：`Arc<Mutex<Box<dyn FnMut>>>` 装箱，`RequestOpts`（含 raw_file 体）
/// 可整体克隆，401 重试重发同一槽。回调参数=(已送字节, 总字节；总字节 0=未知)。
///
/// 纪律：回调内禁阻塞/禁 await（std Mutex 持锁期间执行，同 `UploadSession`
/// 会话表口径）；进度帧由流分块消费驱动，401 重试重发会从 0 重新上报。
#[derive(Clone)]
pub struct RawProgress {
    inner: Option<RawProgressSlot>,
}

impl std::fmt::Debug for RawProgress {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self.inner.is_some() {
            true => "RawProgress(Some)",
            false => "RawProgress(None)",
        })
    }
}

impl RawProgress {
    fn new<F: FnMut(u64, u64) + Send + 'static>(f: F) -> Self {
        RawProgress {
            inner: Some(Arc::new(std::sync::Mutex::new(Box::new(f)))),
        }
    }

    /// 上报一帧（无槽=空操作）。
    pub fn report(&self, done: u64, total: u64) {
        if let Some(slot) = &self.inner {
            let mut cb = slot.lock().unwrap_or_else(|p| p.into_inner());
            cb(done, total);
        }
    }
}

/// 流式体分块大小（64KB）：进度帧粒度 + 单块堆占用；大文件上传峰值 = 本值。
/// 契约无关的内部容量常量（同域 RETRY_BASE_MS 等口径，非用户可配阈值）。
pub const RAW_STREAM_CHUNK_BYTES: usize = 64 * 1024;

impl RequestOpts {
    pub fn new(method: Method, path: impl Into<String>, queue: Queue) -> Self {
        RequestOpts {
            method,
            path: path.into(),
            body: None,
            query: Vec::new(),
            raw_body: None,
            raw_progress: None,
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

    /// 追加 query 参数（可链式多次；键值均自动 URL 编码）。
    pub fn query(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.query.push((key.into(), value.into()));
        self
    }

    /// 裸字节体（与 JSON body 互斥；同给时 raw 优先）。
    pub fn raw_body(mut self, bytes: Vec<u8>, content_type: impl Into<String>) -> Self {
        self.raw_body = Some(RawBody::Bytes {
            bytes,
            content_type: content_type.into(),
        });
        self
    }

    /// 文件流式体（P1-2 大文件上传：分块流转发禁整读堆；路径可重开，
    /// 401 重试与整文件重传安全——见 `ApiClient::send_once` 文件分支）。
    pub fn raw_file(mut self, path: impl Into<PathBuf>, content_type: impl Into<String>) -> Self {
        self.raw_body = Some(RawBody::File {
            path: path.into(),
            content_type: content_type.into(),
        });
        self
    }

    /// 流式体进度回调（Bytes 体忽略；File 体按已送字节上报）。
    pub fn raw_progress<F: FnMut(u64, u64) + Send + 'static>(mut self, f: F) -> Self {
        self.raw_progress = Some(RawProgress::new(f));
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
    async fn build_url(&self, opts: &RequestOpts) -> Result<Url, NetError> {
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
/// 2xx 空体（204 No Content / 空 200，如 media DELETE /api/categories/{id} 实测 204
/// 无响应体 MEDIA-33）= `Ok(Value::Null)`——调用方据 null 判「无体」，与真解码失败
/// （非空体非法 JSON）区分，DELETE 双形态（有体实体/204 无体）由此可辨。
pub fn parse_raw_envelope(
    status: u16,
    bytes: &[u8],
    retry_after: Option<u64>,
) -> Result<Value, NetError> {
    if (200..300).contains(&status) {
        if bytes.iter().all(u8::is_ascii_whitespace) {
            return Ok(Value::Null);
        }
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

    #[test]
    fn raw_body_builder_and_query_pairs() {
        let opts = RequestOpts::new(Method::POST, "/api/media/upload", Queue::Background)
            .query("object_key", "media/space in name.mp4")
            .query("title", " Wonders ")
            .raw_body(vec![1u8, 2, 3], "application/octet-stream");
        assert_eq!(opts.query.len(), 2);
        assert_eq!(opts.query[0].0, "object_key");
        assert_eq!(opts.query[0].1, "media/space in name.mp4");
        let raw = opts.raw_body.as_ref().expect("raw body 应已设置");
        match raw {
            RawBody::Bytes {
                bytes,
                content_type,
            } => {
                assert_eq!(bytes, &vec![1u8, 2, 3]);
                assert_eq!(content_type, "application/octet-stream");
            }
            RawBody::File { .. } => panic!("raw_body builder 应产 Bytes 变体"),
        }
        assert!(opts.raw_progress.is_none(), "Bytes 体不配进度槽");
        // 与 JSON body 互斥由 send_once 分支序保证（raw 优先）；builder 层不拦截同置。
        let both = RequestOpts::new(Method::POST, "/api/media/upload", Queue::Background)
            .body(serde_json::json!({"unused": true}))
            .raw_body(vec![9], "text/plain");
        assert!(both.raw_body.is_some() && both.body.is_some());
    }

    /// P1-2 builder 形态：raw_file 产 File 变体 + raw_progress 独立挂槽；
    /// 文件路径/类型与回调槽解耦（Bytes 体无槽也合法）。
    #[test]
    fn raw_file_builder_and_progress_slot_shape() {
        let opts = RequestOpts::new(Method::POST, "/api/vision/upload", Queue::Background)
            .query("filename", "holiday.jpg")
            .raw_file("D:/photos/holiday.jpg", "application/octet-stream")
            .raw_progress(|_done: u64, _total: u64| {});
        assert_eq!(opts.query.len(), 1);
        match opts.raw_body.as_ref().expect("raw body 应已设置") {
            RawBody::Bytes { .. } => panic!("raw_file builder 应产 File 变体"),
            RawBody::File { path, content_type } => {
                assert_eq!(path, &PathBuf::from("D:/photos/holiday.jpg"));
                assert_eq!(content_type, "application/octet-stream");
            }
        }
        assert!(opts.raw_progress.is_some(), "File 体可配进度槽");
        // Clone 安全（RequestOpts 整体克隆：Arc 槽共享，401 重试复用同一回调）。
        let cloned = opts.clone();
        assert!(cloned.raw_body.is_some() && cloned.raw_progress.is_some());
    }

    #[tokio::test]
    async fn build_url_appends_query_and_query_token() {
        // base.join(path) + query 编码 + QueryToken 尾部 token=（上传/直链双口径）。
        let tokens = Arc::new(TokenStore::new());
        tokens.apply("jwt-3".into(), None, 1800, None).await;
        let limiter = Arc::new(DomainLimiter::new());
        let client = ApiClient::new(
            "http://127.0.0.1:9".parse().expect("url"),
            Arc::clone(&tokens),
            limiter,
        );
        let opts = RequestOpts::new(Method::POST, "/api/media/upload", Queue::Background)
            .query("object_key", "media/a b.mp4")
            .query("content_type", "video/mp4")
            .auth(AuthMode::QueryToken);
        let url = client.build_url(&opts).await.expect("build_url");
        let pairs: Vec<(String, String)> = url
            .query_pairs()
            .map(|(k, v)| (k.into_owned(), v.into_owned()))
            .collect();
        assert!(pairs.contains(&("object_key".into(), "media/a b.mp4".into())));
        assert!(pairs.contains(&("content_type".into(), "video/mp4".into())));
        assert!(pairs.contains(&("token".into(), "jwt-3".into())));
        assert_eq!(url.path(), "/api/media/upload");
    }
}

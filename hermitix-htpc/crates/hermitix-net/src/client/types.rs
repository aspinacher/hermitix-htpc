// net client types (rule-22 split)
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

/// 双信封模式（04 §2.1）：**按域配置**——media（含 /api/discover）Raw 平铺，
/// 其余 Host 宿主信封。逐端点例外（VISION-05 裸字节）走 download/代理路径，
/// 不参与 JSON 信封解析。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Envelope {
    Host,
    Raw,
}

/// 路径 → 信封模式（域配置唯一定义处；契约盘点逐端点响应形态的运行时投影）。
///
/// Raw 判定含 **media 域的 playback 端点组**（`/api/playback/*`）：该组与 media
/// 组同属 media 域（04 §4.1「playback 端点组」），实测回包为 Raw 平铺
/// （基线快照 MEDIA-41 `response_form=Raw` / `live_response_form=Raw`，
/// 服务端 MediaEndpoints.java:111）。原实现只按 `/api/media` 前缀判定，
/// 导致 `/api/playback/record` 被按 Host 信封解析 → Raw 回包无 `code` 字段 →
/// 200 响应被误判为 `Internal("（HTTP 200）")`（2026-12-09 N3 契约回归实证）。
pub fn envelope_for_path(path: &str) -> Envelope {
    if path.starts_with("/api/media")
        || path.starts_with("/api/playback")
        || path == "/api/discover"
    {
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

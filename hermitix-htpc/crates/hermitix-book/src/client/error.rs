// book client error (rule-22 split)
#[allow(unused_imports)]
use crate::client::opts::*;
#[allow(unused_imports)]
use hermitix_net::NetError;
#[allow(unused_imports)]
use hermitix_net::Queue;
#[allow(unused_imports)]
use thiserror::Error;

/// 登录态失效规范文案（`NetError::RefreshFailed` 的 book 域 Display 口径）。
/// 401 单飞刷新失败是登录失效的**主通道**（Host 401 触发刷新，刷新端点失败/
/// 无 refresh 令牌 → RefreshFailed → 本文案）；`Unauthorized` 变体是刷成功后
/// 重试仍 401 的病态通道。两路都代表登录态失效，判据集中于
/// [`BookError::is_session_expired`]，禁止各调用点自行比对字符串。
pub const SESSION_EXPIRED_MESSAGE: &str = "登录状态已失效，请重新登录";

/// book 域统一错误（盘点 §1 错误码表 → 域层变体；上层只 match 本枚举，
/// `user_message` 供 UI 直接展示，不解析 HTTP 细节）。
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum BookError {
    /// 404 资源不存在（书不存在 404 NOT_FOUND）：空态提示。
    #[error("资源不存在: {0}")]
    NotFound(String),
    /// 409 冲突：上传 dedup 命中同名同大小（D-BOO-02）→ 提示重命名或换格式重试。
    #[error("操作冲突: {0}")]
    Conflict(String),
    /// 400/422 参数错误：表单级，透传服务端 message（空白 id / 非法 body）。
    #[error("参数错误: {0}")]
    Validation(String),
    /// 401 双路（Host=HTTP 401 或 code="UNAUTHORIZED"）：登录态失效。
    #[error("未认证或登录已过期")]
    Unauthorized,
    /// 403 无权限：提示不重试。
    #[error("无权限执行该操作")]
    Forbidden,
    /// 429 限流：保留 Retry-After 秒数（None=指数退避）。
    #[error("请求过于频繁，请稍后重试")]
    RateLimited { retry_after_secs: Option<u64> },
    /// 502 外部依赖失败（S3 presign 降级）：降级提示。
    #[error("外部依赖失败: {message}")]
    External { service: String, message: String },
    /// 500 / 传输层 / 客户端内部：兜底提示（文案即 Display，见各变体构造点）。
    #[error("{0}")]
    Internal(String),
}

impl BookError {
    /// 面向上层 UI 的文案（与 `NetError::user_message` 同口径：Display 即文案）。
    pub fn user_message(&self) -> String {
        self.to_string()
    }

    /// 登录态失效双通道判据：`Unauthorized`（401 单飞刷新成功但重试仍 401 的
    /// 病态路径）或 `Internal(SESSION_EXPIRED_MESSAGE)`（刷新失败主路径）。
    /// 读写业务层的「鉴权错不回落本地、必须上抛」分类以此为准（如 reader
    /// load_progress/save_progress）。
    pub fn is_session_expired(&self) -> bool {
        matches!(self, BookError::Unauthorized)
            || matches!(self, BookError::Internal(m) if m == SESSION_EXPIRED_MESSAGE)
    }
}

/// net 错误 → book 域错误（盘点 §1 错误码表分类 → BookError 变体；派工单冻结构口径，
/// 与 learn `net_to_learn` / vision `net_to_vision` / music `net_to_music` 同族逐变体映射）：
/// - `NotFound`/`Conflict`/`Validation(m)` → 同型（net 该两变体不带 message，落规范文案；
///   Validation 透传服务端 message）；
/// - `Unauthorized`/`Forbidden` → 同型；
/// - `RateLimited{retry_after}` → 同型**保留秒数**（退避首选依据）；
/// - `External` → `External{service:"", message:"外部依赖失败"}`（net 变体无 message 体；
///   book EXTERNAL 场景=对象存储降级）；
/// - `Internal(m)` → `Internal(m)`（traceId 上下文已在 net `with_context` 内拼入）；
/// - `Gone`（410，pair TTL 60s）→ `Validation("配对已过期，请重新发起")`；
/// - `Unreachable`/`Timeout`/`Decode`/`RefreshFailed`/`Aborted`/`Busy` →
///   `Internal("<中文语义>")`（文案 = NetError Display 口径）。
///
/// 补充口径（冻结构表未列）：`UnknownEntity`（sync 域专用错，book v1 无登记同步实体）
/// 归 `Validation("同步实体无法识别")`——防误入 Internal。
pub fn net_to_book(e: NetError) -> BookError {
    match e {
        NetError::NotFound => BookError::NotFound(String::from("资源不存在")),
        NetError::Conflict => BookError::Conflict(String::from("操作冲突，请刷新后重试")),
        NetError::Validation(m) => BookError::Validation(m),
        NetError::Unauthorized => BookError::Unauthorized,
        NetError::Forbidden => BookError::Forbidden,
        NetError::RateLimited { retry_after } => BookError::RateLimited {
            retry_after_secs: retry_after,
        },
        NetError::External => BookError::External {
            service: String::new(),
            message: String::from("外部依赖失败"),
        },
        NetError::Internal(m) => BookError::Internal(m),
        NetError::Gone => BookError::Validation(String::from("配对已过期，请重新发起")),
        NetError::Unreachable => BookError::Internal(String::from("无法连接服务端")),
        NetError::Timeout => BookError::Internal(String::from("连接超时")),
        NetError::Decode => BookError::Internal(String::from("响应解析失败")),
        NetError::RefreshFailed => BookError::Internal(String::from(SESSION_EXPIRED_MESSAGE)),
        NetError::Aborted => BookError::Internal(String::from("已取消")),
        NetError::Busy => BookError::Internal(String::from("请求队列繁忙")),
        NetError::UnknownEntity => BookError::Validation(String::from("同步实体无法识别")),
    }
}

/// 信封 data/Raw 顶层 → 域 DTO 反序列化失败（盘点 §1：实体由调用方 DTO 承接）。
/// 归 `Internal("响应解析失败: …")`（与 `NetError::Decode` 同语义，不冒泡 serde 细节）。
pub fn decode_err(e: serde_json::Error) -> BookError {
    BookError::Internal(format!("响应解析失败: {e}"))
}

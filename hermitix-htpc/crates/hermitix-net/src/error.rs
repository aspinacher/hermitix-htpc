//! net 统一错误类型与错误码映射（04 §2.2/§2.3）。
//!
//! 铁律：所有失败路径由本模块分类后透传上层；调用方只 match `NetError`，
//! 不解析 HTTP 细节。文案口径与服务端错误码表逐条对齐（双模式小写下划线/
//! 大写枚举并存）。

use std::time::Duration;

/// 网络栈统一错误（04 §2.2 错误码表的客户端行为列）。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum NetError {
    /// 连接失败/超时/非 JSON（无 status）：UI 文案「无法连接服务端」。
    #[error("无法连接服务端")]
    Unreachable,
    /// 连接超时：UI 文案「连接超时」。
    #[error("连接超时")]
    Timeout,
    /// 响应解析失败：UI 文案「响应解析失败」。
    #[error("响应解析失败")]
    Decode,
    /// 401 双路（Raw=HTTP 401；Host=code=="UNAUTHORIZED"）：单飞续期→失败 LogoutRequired。
    #[error("未认证或登录已过期")]
    Unauthorized,
    /// 403 无权限/分级拦截：提示不重试。
    #[error("无权限执行该操作")]
    Forbidden,
    /// 404 资源不存在：空态提示。注意 DELETE 类按成功处理（幂等总表，上层策略）。
    #[error("资源不存在")]
    NotFound,
    /// 409 冲突：lobby 冲突中心/刷新重试。
    #[error("操作冲突，请刷新后重试")]
    Conflict,
    /// 410 pair 过期：重建配对（§3.2）。
    #[error("配对已过期")]
    Gone,
    /// 429 限流：读 Retry-After 头退避（秒；None=按指数退避）。
    #[error("请求过于频繁，请稍后重试")]
    RateLimited { retry_after: Option<u64> },
    /// 400 bad_request / 422 VALIDATION：表单级，透传 message。
    #[error("参数错误: {0}")]
    Validation(String),
    /// 400 unknown entity（sync push 实体名单数形误判，S1 阻断项）。
    #[error("同步实体无法识别")]
    UnknownEntity,
    /// 502 EXTERNAL：外部依赖（刮削/Steam 代理）失败，降级提示。
    #[error("外部依赖失败")]
    External,
    /// 500 INTERNAL：兜底提示 + traceId 上报。
    #[error("服务端内部错误{0}")]
    Internal(String),
    /// DomainLimiter.acquire 500ms 超时：UI 走防抖不堆积。
    #[error("请求队列繁忙")]
    Busy,
    /// 单飞续期失败（刷新端点本身 401/网络错）：清 access/refresh、保留 remember。
    #[error("登录状态已失效，请重新登录")]
    RefreshFailed,
    /// 流式/下载自行中止（调用方取消）。
    #[error("已取消")]
    Aborted,
}

impl NetError {
    /// 建议退避时长：429 有头按头（秒），无头按指数 1s→2s→4s 封顶 30s（04 §2.3）。
    pub fn backoff(&self, attempt: u32) -> Option<Duration> {
        match self {
            NetError::RateLimited {
                retry_after: Some(s),
            } => Some(Duration::from_secs(*s)),
            NetError::RateLimited { retry_after: None } => {
                Some(Duration::from_secs(1u64 << attempt.min(5)).min(Duration::from_secs(30)))
            }
            NetError::Unreachable | NetError::Timeout => {
                Some(Duration::from_millis(300 * (1u64 << attempt.min(4))))
            }
            _ => None,
        }
    }

    /// 是否触发 401 单飞续期重试（§6.2）：仅 Unauthorized 且非 auth 端点。
    pub fn triggers_refresh(&self) -> bool {
        matches!(self, NetError::Unauthorized)
    }

    /// 面向上层 UI 的文案（media auth.rs 平移口径）。
    pub fn user_message(&self) -> String {
        self.to_string()
    }
}

/// Host 信封失败体解析结果（04 §2.1：`{code,message,data,traceId}`）。
#[derive(Debug, Clone)]
pub struct HostFailure {
    pub code: String,
    pub message: String,
    pub trace_id: Option<String>,
}

/// Raw 平铺失败体解析结果（04 §2.1：`{code,message}` 小写下划线）。
#[derive(Debug, Clone)]
pub struct RawFailure {
    pub code: String,
    pub message: String,
}

/// 错误码字符串 → NetError（Host 大写枚举 + Raw 小写下划线合一映射，04 §2.2）。
pub fn classify_code(code: &str) -> NetError {
    match code.to_ascii_lowercase().as_str() {
        "unauthorized" => NetError::Unauthorized,
        "forbidden" => NetError::Forbidden,
        "not_found" => NetError::NotFound,
        "conflict" => NetError::Conflict,
        "gone" => NetError::Gone,
        "rate_limited" => NetError::RateLimited { retry_after: None },
        "bad_request" => NetError::Validation(String::new()),
        "validation" => NetError::Validation(String::new()),
        "unknown entity" => NetError::UnknownEntity,
        "external" => NetError::External,
        "internal" => NetError::Internal(String::new()),
        "range_not_satisfiable" => NetError::Validation("Range 越界".into()),
        // P1-4 尺寸守卫：宿主 ErrorCode.PAYLOAD_TOO_LARGE / media 平铺 payload_too_large（413）
        "payload_too_large" => NetError::Validation("内容超过大小上限".into()),
        other => NetError::Internal(format!("（错误码 {other}）")),
    }
}

/// HTTP 状态 → NetError（无错误码体的兜底路径，如 502 HTML 页面）。
pub fn classify_status(status: u16) -> NetError {
    match status {
        400 => NetError::Validation(String::new()),
        401 => NetError::Unauthorized,
        403 => NetError::Forbidden,
        404 => NetError::NotFound,
        409 => NetError::Conflict,
        410 => NetError::Gone,
        416 => NetError::Validation("Range 越界".into()),
        422 => NetError::Validation(String::new()),
        // P1-4 尺寸守卫（BodyReads 出口）：读取体超 128MB 上限的 413 归验证类而非 Internal
        413 => NetError::Validation("内容超过大小上限".into()),
        429 => NetError::RateLimited { retry_after: None },
        502 => NetError::External,
        500..=599 => NetError::Internal(String::new()),
        other => NetError::Internal(format!("（HTTP {other}）")),
    }
}

/// 从响应头读 Retry-After（秒，04 §2.3：429 退避首选依据）。
pub fn parse_retry_after(headers: &reqwest::header::HeaderMap) -> Option<u64> {
    headers
        .get(reqwest::header::RETRY_AFTER)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.trim().parse::<u64>().ok())
}

/// 把 message/traceId 回填进分类结果（保错误语义、补上下文）。
pub fn with_context(err: NetError, message: &str, trace_id: Option<&str>) -> NetError {
    let msg = message.to_string();
    let tr = trace_id
        .map(|t| format!("（traceId {t}）"))
        .unwrap_or_default();
    match err {
        NetError::Validation(_) => NetError::Validation(msg),
        NetError::Internal(_) => NetError::Internal(format!("{msg}{tr}")),
        NetError::RateLimited { retry_after } => NetError::RateLimited { retry_after },
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_codes_map_to_variants() {
        assert_eq!(classify_code("UNAUTHORIZED"), NetError::Unauthorized);
        assert_eq!(classify_code("FORBIDDEN"), NetError::Forbidden);
        assert_eq!(classify_code("unknown entity"), NetError::UnknownEntity);
        assert!(matches!(
            classify_code("RATE_LIMITED"),
            NetError::RateLimited { .. }
        ));
    }

    #[test]
    fn raw_lowercase_codes_map_same() {
        assert_eq!(classify_code("unauthorized"), NetError::Unauthorized);
        assert_eq!(classify_code("not_found"), NetError::NotFound);
        assert_eq!(classify_code("conflict"), NetError::Conflict);
    }

    #[test]
    fn status_fallback_maps() {
        assert_eq!(classify_status(401), NetError::Unauthorized);
        assert_eq!(classify_status(404), NetError::NotFound);
        assert_eq!(
            classify_status(429),
            NetError::RateLimited { retry_after: None }
        );
        assert_eq!(classify_status(502), NetError::External);
        // P1-4：413 不再落 Internal，归验证类
        assert!(matches!(classify_status(413), NetError::Validation(_)));
    }

    #[test]
    fn payload_too_large_codes_map() {
        // 宿主信封码 PAYLOAD_TOO_LARGE 与 media 平铺码 payload_too_large 同归一类
        assert!(matches!(
            classify_code("PAYLOAD_TOO_LARGE"),
            NetError::Validation(_)
        ));
        assert!(matches!(
            classify_code("payload_too_large"),
            NetError::Validation(_)
        ));
    }

    #[test]
    fn backoff_caps_and_respects_header() {
        let with_header = NetError::RateLimited {
            retry_after: Some(7),
        };
        assert_eq!(with_header.backoff(9), Some(Duration::from_secs(7)));
        let exponential = NetError::RateLimited { retry_after: None };
        assert_eq!(exponential.backoff(0), Some(Duration::from_secs(1)));
        assert_eq!(exponential.backoff(5), Some(Duration::from_secs(30)));
        assert_eq!(NetError::NotFound.backoff(0), None);
    }

    #[test]
    fn context_fills_validation_and_internal() {
        assert!(matches!(
            with_context(classify_code("BAD_REQUEST"), "字段缺失", Some("t_1")),
            NetError::Validation(m) if m == "字段缺失"
        ));
        assert!(matches!(
            with_context(classify_code("INTERNAL"), "boom", Some("t_2")),
            NetError::Internal(m) if m.contains("t_2")
        ));
    }
}

// net client envelope parsing (rule-22 split)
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

/// 旧 access 快照（双重检查比对用）。
pub fn snapshot_with(access: &Option<String>) -> crate::token_store::TokenSnapshot {
    crate::token_store::TokenSnapshot {
        access: access.clone(),
        ..Default::default()
    }
}

pub fn is_auth_endpoint(path: &str) -> bool {
    path.starts_with("/api/auth/")
}

pub fn map_send_error(e: reqwest::Error) -> NetError {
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

pub fn apply_rate_after(err: NetError, retry_after: Option<u64>) -> NetError {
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

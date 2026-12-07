//! ApiClient 执行器（04 §6.1/§6.2：URL 拼装 → 鉴权注入 → 限流队列 → 双信封
//! 解析 → 401 单飞 → 重试一次）。
//!
//! 铁律（xtask conflicts grep 门禁）：域 crate 禁直接 import reqwest，
//! 一切经各域 `api.rs` 门面调 `ApiClient::request`。本文件是 hermitix-net
//! 对外的唯一 HTTP 出口。

#[allow(unused_imports)]
use std::path::PathBuf;
#[allow(unused_imports)]
use std::sync::Arc;
#[allow(unused_imports)]
use std::time::{Duration, Instant};

#[allow(unused_imports)]
use reqwest::{Method, Response};
#[allow(unused_imports)]
use serde_json::Value;
#[allow(unused_imports)]
use tokio::sync::Mutex;
#[allow(unused_imports)]
use url::Url;

#[allow(unused_imports)]
use crate::error::{classify_code, classify_status, parse_retry_after, with_context, NetError};
#[allow(unused_imports)]
use crate::limiter::{DomainLimiter, Queue};
#[allow(unused_imports)]
use crate::token_store::TokenStore;

pub mod core;
pub mod parse;
pub mod types;

pub use core::ApiClient;
pub use parse::{extract_trace_id, parse_host_envelope, parse_raw_envelope};
pub use types::{
    envelope_for_path, AuthMode, Envelope, RawBody, RawProgress, RequestOpts,
    RAW_STREAM_CHUNK_BYTES,
};

#[path = "client/tests.rs"]
#[cfg(test)]
mod tests;

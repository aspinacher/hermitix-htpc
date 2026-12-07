//! download（04 §6.3 net::download：**全域唯一下载实现**，M1-B）。
//!
//! 职责（唯一事实来源 = 04 §6.3）：
//! - TokenBucket 限速：全局一桶持全账户带宽（`config.network.bandwidth_limit_kbps`，
//!   0=不限）；四优先级出队（直链播放 > 交互加载 > 后台下载 > 转码产物）；
//!   Background 默认限 4MB/s。优先级与 `limiter::Queue` 是不同分层：优先级决定
//!   令牌桶出队顺序，Queue 决定 ApiClient 短请求限流（下载任务归属
//!   `Queue::Background`，见 `with_limiter`，M1 默认不挂）。
//! - Range 断点续传：`<name>.part` + `<name>.part.meta`（已收字节/段完成位图/etag）；
//!   `Range: bytes={start}-` 逐块追加；etag 不一致 → 删 `.part` 从头重下。
//! - 校验：完成后全量 sha256（流式边写边算，禁整文件读内存）；不符作废重下（≤2 次）。
//! - 暂停 = 停止取令牌不杀任务（状态 Paused，.part 保留续传）；取消（Aborted）
//!   删 `.part`/`.meta`；崩溃恢复扫描 `.part` 无对应 meta → Background 低优先级回收。
//! - presign 缓存过期检查：缓存读写属 hermitix-cache；本模块只暴露 `needs_renew`
//!   纯函数（`expires_at` 判定，§6.2 预刷前 5 分钟口径）。presign URL 带签名，
//!   **禁入日志**——`safe_url_for_log` 只留 host+path，query 一律剥离。
//!
//! 边界（04 §6.3）：播放路径不经 download（mpv 直连 proxy_url/直链）；本引擎不经
//! ApiClient 双信封解析（206/Range 裸字节流，`client.rs` 信封只服务 JSON 端点），
//! 因此持有独立 reqwest::Client，但仍受本文件 TokenBucket 限速。

pub mod engine;
pub mod ops;
pub mod ratelimit;
pub mod types;

pub use engine::{DownloadEngine, OrphanPart, TaskEntry, TaskTable};
pub use ratelimit::TokenBucket;
pub use types::{needs_renew, parse_content_range, safe_url_for_log, to_hex};
pub use types::{
    DownloadId, DownloadPriority, DownloadProgress, DownloadState, DownloadTask,
    BACKGROUND_CAP_BYTES_PER_SEC, IO_BLOCK, MAX_RETRIES, PRESIGN_RENEW_LEAD_SECS, SEGMENT_SIZE,
};

#[path = "download/tests.rs"]
#[cfg(test)]
mod tests;

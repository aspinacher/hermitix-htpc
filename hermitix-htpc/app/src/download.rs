//! 全域下载引擎（⑯轮 · Q-P23）：**进程级单例**。
//!
//! 方案锚点：04 §6.3 + net/download/engine.rs:118「**全域下载引擎**（进程内单实例语义，
//! 经 `Arc<DownloadEngine>` 共享）」；F4:74「media.downloads｜**全域下载统一入口**：
//! 视频/书籍同页同队列，全域唯一实现 = net::download」。
//!
//! 纪律：
//! - **一份队列**：此前 vision 域与 reader 域**各持一个 engine** → 两个队列（偏离方案）
//!   → 本模块统一持有，vision/reader 改调本模块（**纠正实现偏离方案**，非新设计）；
//! - 限速：engine 的限速是**构造参数**（0=不限速）→ 本模块以 `new(0)` 构造
//!   （`[network] bandwidth_limit_kbps` 归网络配置批，**禁臆造限速值**）；
//! - 构造**惰性**（首次用到才建）→ 冷启动无多余 HTTP 客户端。

use std::sync::{Arc, OnceLock};

use hermitix_net::download::DownloadEngine;

/// 进程级下载引擎单例（`OnceLock` 惰性构造；**全域唯一**）。
static ENGINE: OnceLock<std::result::Result<Arc<DownloadEngine>, String>> = OnceLock::new();

/// ⑳轮（Q-P27）：**构造期初始限速**（kbps；0=不限速）——启动时从配置读入。
///
/// 语义：engine 惰性构造 → 配置值必须**先于**首次构造记入（否则首启动不限速，
/// 与「重启后保留」口径分裂）。构造后仍可运行时改（`set_bandwidth_limit_kbps`）。
static INITIAL_LIMIT_KBPS: OnceLock<u32> = OnceLock::new();

/// 记入**构造期**初始限速（启动时从 `[network] bandwidth_limit_kbps` 读入）。
///
/// 只在 engine **尚未构造**时生效（构造后改限速请走运行时 API）。
pub fn set_initial_limit_kbps(kbps: u32) {
    let _ = INITIAL_LIMIT_KBPS.set(kbps);
}

/// 取全域下载引擎（进程内唯一实例；Err=构造失败的人读原因）。
pub fn engine() -> Result<Arc<DownloadEngine>, String> {
    ENGINE
        .get_or_init(|| {
            // DownloadEngine::new 同步构造（reqwest Client 内部共享池）。
            // ⑳轮（Q-P27）：构造期限速取启动配置（未配置 → 0 = 不限速）。
            let limit = INITIAL_LIMIT_KBPS.get().copied().unwrap_or(0);
            DownloadEngine::new(limit)
                .map(Arc::new)
                .map_err(|error| format!("下载引擎初始化失败：{error}"))
        })
        .clone()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// ⑯轮（Q-P23）：**同一实例**（两份 engine = 两个队列，偏离方案「进程内单实例」）。
    #[test]
    fn engine_is_process_wide_singleton() {
        let first = engine().expect("engine");
        let second = engine().expect("engine");
        assert!(
            Arc::ptr_eq(&first, &second),
            "全域下载引擎须为同一实例（否则是两个队列）"
        );
    }
}

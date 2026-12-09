//! 播放进度补报重放（rule-22 按主题拆分；app/src/media.rs 母册留指针）。
//!
//! 内容：把本地待补报队列（⑯轮 media_playback_outbox）重新打到服务端。
//!
//! 关键口径：
//! - **触发点 = ① app 启动即补报一次 + ② 每次进度上报 tick 顺带补报一批**
//!   （**不新增独立常驻任务**：`ConfigStore` 是 `Rc<RefCell<…>>` 非 Send，
//!   且地址需跟随设置页变更 → 复用已有上报路径的 client/地址/tokens）；
//! - **禁依赖 `progress_server_url`**（该快照在**停止播放时清空** → 停止后仍需补报）；
//! - **失败静默**（不打断启动/播放，禁弹框）；诊断只记 stderr。

use super::*;

/// 补报单批上限（禁无界重放：一次最多打这么多条）。
pub(super) const REPLAY_BATCH_LIMIT: i64 = 20;

/// 执行一次补报重放（成功 → 删本地行 / 失败 → attempts+1 + 失败即止）。
///
/// 返回 `None` = **无法发起**（无服务端地址 / 无登录令牌 / client 构造失败）→ 静默跳过。
pub(super) async fn replay_once(
    pool: &hermitix_media::SqlitePool,
    server_url: &str,
    tokens: Option<Arc<hermitix_net::TokenStore>>,
) -> Option<hermitix_media::history::PendingPlaybackStats> {
    let client = match tokens {
        Some(tokens) => MediaClient::connect_with_tokens(server_url, tokens)
            .await
            .ok()?,
        None => MediaClient::connect(server_url).await.ok()?,
    };
    let stats = hermitix_media::history::replay_pending_playback(&client, pool, REPLAY_BATCH_LIMIT)
        .await
        .ok()?;
    if stats.succeeded > 0 || stats.failed > 0 {
        eprintln!(
            "[media] 播放进度补报：扫描 {} 条，成功 {} 条，失败 {} 条",
            stats.scanned, stats.succeeded, stats.failed
        );
    }
    Some(stats)
}

/// **启动即补报**（app 装配时发起一次；覆盖「上次离线攒下」的常见场景）。
///
/// 地址取 **登录快照**（`login_bridge.server_url_snapshot()`）——**不取**
/// `progress_server_url`（停止播放即清空）。失败**静默**（不打断启动）。
pub(super) fn spawn_startup_replay(shared: Arc<BridgeShared>, server_url: Option<String>) {
    let Some(server_url) = server_url else {
        return;
    };
    let handle = shared.handle.clone();
    handle.spawn(async move {
        let Ok(pool) = ensure_pool(&shared).await else {
            return;
        };
        let tokens = {
            let guard = shared.session.lock().await;
            guard.as_ref().map(|adapter| adapter.tokens())
        };
        let _ = replay_once(&pool, &server_url, tokens).await;
    });
}

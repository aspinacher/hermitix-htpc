// media sync engine (rule-22 split)
#[allow(unused_imports)]
use super::pipeline::*;
#[allow(unused_imports)]
use super::wire::*;
#[allow(unused_imports)]
use super::{Arc, MediaClient, MediaError, BATCH_LIMIT, POLL_INTERVAL, PULL_LIMIT};
#[allow(unused_imports)]
use hermitix_net::Queue;
#[allow(unused_imports)]
use sqlx::SqlitePool;
#[allow(unused_imports)]
use std::sync::atomic::{AtomicU64, Ordering};
#[allow(unused_imports)]
use std::time::Duration;

/// push-only 同步引擎：pool + net 收敛态 MediaClient（Bearer 内部注入）。
/// `spawn` 后台托管 3s 轮询 `run_cycle`；调用方持 JoinHandle，drop 即中止。
pub struct SyncEngine {
    pub pool: SqlitePool,
    pub client: Arc<MediaClient>,
    pub cycle: AtomicU64,
}

impl SyncEngine {
    pub fn new(pool: SqlitePool, client: Arc<MediaClient>) -> Self {
        SyncEngine {
            pool,
            client,
            cycle: AtomicU64::new(0),
        }
    }

    /// 启动引擎：tokio 任务内 3s 间隔轮询 run_cycle（push/pull 各一次）。
    /// TODO(M3-c+)：WS 触发（hermitix-net SyncWsClient `/ws/sync` Push 事件 →
    /// 立即 run_cycle）待 net ws 会话在 media 域接线，本批不接、禁臆造。
    pub fn spawn(pool: SqlitePool, client: Arc<MediaClient>) -> tokio::task::JoinHandle<()> {
        let engine = Self::new(pool, client);
        tokio::spawn(async move {
            loop {
                if let Err(e) = engine.run_cycle().await {
                    eprintln!("[media-sync] cycle error: {e}");
                }
                tokio::time::sleep(POLL_INTERVAL).await;
            }
        })
    }

    /// 单轮推送：collect_outbox（attempts 退避窗口 + force 批次合并）→ post_json
    /// → mark_pushed（三分支）。
    pub async fn push_once(&self) -> Result<(), MediaError> {
        // cycle 从 1 起（与退避窗口折算口径一致：attempts>0 行不在 cycle=1 放行）
        let cycle = self.cycle.fetch_add(1, Ordering::Relaxed) + 1;
        let (entries, changes, force) = collect_outbox(&self.pool, cycle).await?;
        if changes.is_empty() {
            return Ok(());
        }
        let req = PushReq { changes, force };
        let resp = self
            .client
            .post_json::<PushResp, _>("/api/sync/push", &req, Queue::Background)
            .await?;
        mark_pushed(&self.pool, &entries, &resp).await
    }

    /// 单轮拉取：sync_state 游标（full_resync → cursor=0）→ get_query → 回退守卫
    /// （should_full_resync → 标记 full_resync 下轮重拉）→ apply 预处理（预留）
    /// → write_cursor（MAX 单调 + 清 full_resync）。
    pub async fn pull_once(&self) -> Result<(), MediaError> {
        let (stored, full_resync) = read_cursor(&self.pool).await?;
        let cursor = if full_resync { 0 } else { stored };
        let cursor_q = cursor.to_string();
        let resp = self
            .client
            .get_query::<PullResp>(
                "/api/sync/pull",
                &[("cursor", cursor_q.as_str()), ("limit", PULL_LIMIT)],
                Queue::Background,
            )
            .await?;
        // 游标回退（03 §5.2）：响应游标小于本地 → 丢弃响应 + full_resync=1 下轮全量重拉
        if should_full_resync(stored, resp.cursor) {
            return mark_full_resync(&self.pool).await;
        }
        let full_mode = cursor <= 0;
        apply_pull(&resp, full_mode);
        // MAX 兜底只增不回退；写入即视为本轮拉取完成，清 full_resync 标志
        write_cursor(&self.pool, resp.cursor).await
    }

    /// 一个完整轮次：先 push 后 pull（范本 lobby 序）。
    pub async fn run_cycle(&self) -> Result<(), MediaError> {
        self.push_once().await?;
        self.pull_once().await
    }
}

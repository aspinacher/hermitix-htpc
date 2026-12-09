//! 播放进度补报队列仓储（⑯轮 · Q-P11）：服务端上报失败时**本地留存待补报**（进度不丢）。
//!
//! 关键口径：
//! - **独立表** `media_playback_outbox`（禁复用 `sync_outbox`）：sync 走 `/api/sync/push`，
//!   服务端**未注册**任何 media 进度实体（归档实证）→ 复用会永驻 pending、永不补报成功；
//! - **同 media_id 覆盖**（upsert）：补报语义 = 服务端 upsert LWW → 只留**最新**进度
//!   （禁累积历史行：队列无界增长 + 旧位置无意义）；
//! - 取待补报按 `updated_at` 升序（**稳定序**，禁随机序）。

/// 待补报播放进度行（media_playback_outbox 全列）。
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct PlaybackOutboxRow {
    pub media_id: String,
    pub position_seconds: i64,
    pub duration_seconds: Option<i64>,
    pub attempts: i64,
    pub last_error: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

/// 入队一条待补报进度（**upsert**：同 media_id 覆盖为最新位置）。
///
/// - `attempts` **累加保留**（重试预算连续计数，禁覆盖归零）；
/// - `last_error` 更新为本次失败原因；`updated_at` 刷新（稳定序依据）。
pub async fn enqueue_playback<'e, E>(
    executor: E,
    media_id: &str,
    position_seconds: i64,
    duration_seconds: Option<i64>,
    error: &str,
) -> Result<u64, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let res = sqlx::query(
        "INSERT INTO media_playback_outbox(media_id, position_seconds, duration_seconds, attempts, last_error) \
         VALUES(?,?,?,1,?) \
         ON CONFLICT(media_id) DO UPDATE SET \
         position_seconds = excluded.position_seconds, \
         duration_seconds = excluded.duration_seconds, \
         attempts = media_playback_outbox.attempts + 1, \
         last_error = excluded.last_error, \
         updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now')",
    )
    .bind(media_id)
    .bind(position_seconds)
    .bind(duration_seconds)
    .bind(error)
    .execute(executor)
    .await?;
    Ok(res.rows_affected())
}

/// 取待补报批次（按 `updated_at` 升序稳定序；limit ≤0 → 空批）。
pub async fn list_pending_playback<'e, E>(
    executor: E,
    limit: i64,
) -> Result<Vec<PlaybackOutboxRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    if limit <= 0 {
        return Ok(Vec::new());
    }
    let rows: Vec<PlaybackOutboxRow> = sqlx::query_as(
        "SELECT media_id, position_seconds, duration_seconds, attempts, last_error, created_at, updated_at \
                        FROM media_playback_outbox ORDER BY updated_at ASC LIMIT ?",
    )
    .bind(limit)
    .fetch_all(executor)
    .await?;
    Ok(rows)
}

/// 补报成功后删除该行（进度已到服务端 → 本地待补报副本无意义）。
pub async fn delete_playback<'e, E>(executor: E, media_id: &str) -> Result<u64, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let res = sqlx::query("DELETE FROM media_playback_outbox WHERE media_id = ?")
        .bind(media_id)
        .execute(executor)
        .await?;
    Ok(res.rows_affected())
}

/// 补报失败登记一次尝试（attempts+1 + last_error；**行保留**待下次重试）。
pub async fn mark_playback_attempt<'e, E>(
    executor: E,
    media_id: &str,
    error: &str,
) -> Result<u64, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let res = sqlx::query(
        "UPDATE media_playback_outbox \
         SET attempts = attempts + 1, last_error = ?, \
         updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now') \
         WHERE media_id = ?",
    )
    .bind(error)
    .bind(media_id)
    .execute(executor)
    .await?;
    Ok(res.rows_affected())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::run_migrations;
    use sqlx::SqlitePool;

    async fn pool() -> SqlitePool {
        // 范式：内存库（crates/hermitix-media/src/player/tests_contract.rs 同款）。
        let pool = SqlitePool::connect("sqlite::memory:").await.unwrap();
        run_migrations(&pool).await.unwrap();
        pool
    }

    /// ⑯轮（Q-P11）：同 media_id 覆盖为最新位置（正例）+ 取待补报稳定序（反例锚）。
    #[tokio::test]
    async fn enqueue_overwrites_same_media_to_latest_position() {
        let pool = pool().await;
        enqueue_playback(&pool, "m1", 100, Some(300), "offline")
            .await
            .unwrap();
        enqueue_playback(&pool, "m1", 200, Some(300), "offline-2")
            .await
            .unwrap();
        let rows = list_pending_playback(&pool, 10).await.unwrap();
        assert_eq!(rows.len(), 1, "同 media_id 只留一行（禁累积历史）");
        assert_eq!(rows[0].position_seconds, 200, "应覆盖为最新位置");
        assert_eq!(rows[0].attempts, 2, "attempts 累加保留（重试预算连续）");
        assert_eq!(rows[0].last_error.as_deref(), Some("offline-2"));
    }

    /// ⑯轮（Q-P11）：补报成功删除该行；失败登记 attempts + 保留行（待下次重试）。
    #[tokio::test]
    async fn delete_after_success_and_attempt_keeps_row() {
        let pool = pool().await;
        enqueue_playback(&pool, "m1", 100, Some(300), "offline")
            .await
            .unwrap();
        mark_playback_attempt(&pool, "m1", "retry-failed")
            .await
            .unwrap();
        let rows = list_pending_playback(&pool, 10).await.unwrap();
        assert_eq!(rows.len(), 1, "失败后行保留（待补报）");
        assert_eq!(rows[0].attempts, 2);
        assert_eq!(rows[0].last_error.as_deref(), Some("retry-failed"));
        assert_eq!(delete_playback(&pool, "m1").await.unwrap(), 1);
        assert!(list_pending_playback(&pool, 10).await.unwrap().is_empty());
        // 反例：删除不存在行 → 0（禁假成功）。
        assert_eq!(delete_playback(&pool, "m-not-there").await.unwrap(), 0);
    }

    /// ⑯轮（Q-P11）：limit ≤0 → 空批（禁无限取全表）。
    #[tokio::test]
    async fn non_positive_limit_returns_empty_batch() {
        let pool = pool().await;
        enqueue_playback(&pool, "m1", 100, Some(300), "offline")
            .await
            .unwrap();
        assert!(list_pending_playback(&pool, 0).await.unwrap().is_empty());
        assert!(list_pending_playback(&pool, -1).await.unwrap().is_empty());
    }
}

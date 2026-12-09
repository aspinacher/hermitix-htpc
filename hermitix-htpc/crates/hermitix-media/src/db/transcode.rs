//! media_transcode_tasks 投影仓储（03 卷 §4.1）：转码任务状态本地缓存。
//! MED-21 三级降级状态机可见：pending→running→ready/failed/canceled；
//! 非法状态由 DB CHECK(status IN (...)) 拒绝（sqlx::Error 上抛）。

/// 转码任务投影行。
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct TranscodeTaskRow {
    pub task_id: String,
    pub media_id: String,
    /// 服务端转码档位名（档位归属归服务端，MED-23）。
    pub profile: Option<String>,
    pub status: String,
    /// PlayResponse.transcode_available。
    pub hls_ready: bool,
}

/// upsert 任务（ON CONFLICT(task_id) DO UPDATE 全业务列 + updated_at）。
pub async fn upsert_task<'e, E>(executor: E, row: &TranscodeTaskRow) -> Result<u64, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let res = sqlx::query(
        "INSERT INTO media_transcode_tasks(task_id, media_id, profile, status, hls_ready, created_at, updated_at) \
         VALUES(?,?,?,?,?, strftime('%Y-%m-%dT%H:%M:%fZ','now'), strftime('%Y-%m-%dT%H:%M:%fZ','now')) \
         ON CONFLICT(task_id) DO UPDATE SET \
         media_id = excluded.media_id, profile = excluded.profile, \
         status = excluded.status, hls_ready = excluded.hls_ready, \
         updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now')",
    )
    .bind(&row.task_id)
    .bind(&row.media_id)
    .bind(row.profile.as_deref())
    .bind(&row.status)
    .bind(row.hls_ready)
    .execute(executor)
    .await?;
    Ok(res.rows_affected())
}

/// 按 task_id 读单个任务。
pub async fn get_task<'e, E>(
    executor: E,
    task_id: &str,
) -> Result<Option<TranscodeTaskRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let row: Option<TranscodeTaskRow> = sqlx::query_as(
        "SELECT task_id, media_id, profile, status, hls_ready \
                        FROM media_transcode_tasks WHERE task_id = ?",
    )
    .bind(task_id)
    .fetch_optional(executor)
    .await?;
    Ok(row)
}

/// 按 media_id 列任务（ORDER BY created_at；命中 idx_transcode_media）。
pub async fn list_by_media<'e, E>(
    executor: E,
    media_id: &str,
) -> Result<Vec<TranscodeTaskRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let rows: Vec<TranscodeTaskRow> = sqlx::query_as(
        "SELECT task_id, media_id, profile, status, hls_ready \
                        FROM media_transcode_tasks WHERE media_id = ? ORDER BY created_at",
    )
    .bind(media_id)
    .fetch_all(executor)
    .await?;
    Ok(rows)
}

/// ⑮轮：列**全部**本地任务（转码页任务队列；ORDER BY created_at DESC，新任务在前）。
///
/// 原型 P13 的「任务队列」形态需要全量视图——域层原只有 `list_by_media`（按条目列）。
pub async fn list_all_tasks<'e, E>(executor: E) -> Result<Vec<TranscodeTaskRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let rows: Vec<TranscodeTaskRow> = sqlx::query_as(
        "SELECT task_id, media_id, profile, status, hls_ready \
                        FROM media_transcode_tasks ORDER BY created_at DESC",
    )
    .fetch_all(executor)
    .await?;
    Ok(rows)
}

/// 状态迁移（MED-21）：UPDATE status/hls_ready/updated_at；
/// 非法状态（如 'done'）由 DB CHECK 拒绝，返回 sqlx::Error。
pub async fn transition<'e, E>(
    executor: E,
    task_id: &str,
    status: &str,
    hls_ready: bool,
) -> Result<u64, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let res = sqlx::query(
        "UPDATE media_transcode_tasks SET status = ?, hls_ready = ?, \
         updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE task_id = ?",
    )
    .bind(status)
    .bind(hls_ready)
    .bind(task_id)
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
        let pool = crate::db::connect("sqlite::memory:").await.unwrap();
        run_migrations(&pool).await.unwrap();
        pool
    }

    fn task(task_id: &str, media_id: &str, status: &str) -> TranscodeTaskRow {
        TranscodeTaskRow {
            task_id: task_id.into(),
            media_id: media_id.into(),
            profile: Some("hls-1080p".into()),
            status: status.into(),
            hls_ready: false,
        }
    }

    /// upsert→get 往返。
    #[tokio::test]
    async fn upsert_then_get() {
        let pool = pool().await;
        upsert_task(&pool, &task("t1", "m1", "pending"))
            .await
            .unwrap();
        let got = get_task(&pool, "t1").await.unwrap().unwrap();
        assert_eq!(got.media_id, "m1");
        assert_eq!(got.status, "pending");
        assert!(!got.hls_ready);
        assert_eq!(got.profile.as_deref(), Some("hls-1080p"));
    }

    /// pending→running→ready 链（hls_ready 随 ready 翻真）。
    #[tokio::test]
    async fn transition_chain_pending_running_ready() {
        let pool = pool().await;
        upsert_task(&pool, &task("t1", "m1", "pending"))
            .await
            .unwrap();
        assert_eq!(transition(&pool, "t1", "running", false).await.unwrap(), 1);
        assert_eq!(transition(&pool, "t1", "ready", true).await.unwrap(), 1);
        let got = get_task(&pool, "t1").await.unwrap().unwrap();
        assert_eq!(got.status, "ready");
        assert!(got.hls_ready);
        // 不存在任务：影响 0 行。
        assert_eq!(transition(&pool, "nope", "failed", false).await.unwrap(), 0);
    }

    /// 非法状态 'done' 触发 DB CHECK 报错。
    #[tokio::test]
    async fn transition_rejects_unknown_status() {
        let pool = pool().await;
        upsert_task(&pool, &task("t1", "m1", "pending"))
            .await
            .unwrap();
        assert!(transition(&pool, "t1", "done", false).await.is_err());
        // upsert 同样受 CHECK 约束。
        assert!(upsert_task(&pool, &task("t2", "m1", "done")).await.is_err());
    }

    /// list_by_media 按 created_at 升序返回同影片多任务。
    #[tokio::test]
    async fn list_by_media_orders_by_created_at() {
        let pool = pool().await;
        upsert_task(&pool, &task("t1", "m1", "pending"))
            .await
            .unwrap();
        upsert_task(&pool, &task("t2", "m1", "ready"))
            .await
            .unwrap();
        upsert_task(&pool, &task("t3", "m2", "pending"))
            .await
            .unwrap();
        let m1 = list_by_media(&pool, "m1").await.unwrap();
        assert_eq!(m1.len(), 2);
        assert_eq!(m1[0].task_id, "t1");
        assert_eq!(m1[1].task_id, "t2");
        assert!(list_by_media(&pool, "m9").await.unwrap().is_empty());
    }
}

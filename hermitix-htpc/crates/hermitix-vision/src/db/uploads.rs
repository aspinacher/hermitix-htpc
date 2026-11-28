//! vision_uploads 仓储（03 卷 §4.2）：VIS-36 上传队列本地持久化（崩溃/重启后可恢复）。
//! 状态机闭集 queued→uploading→done|failed|canceled（DB CHECK 兜底，非法态上抛 sqlx::Error）。
//! file_path 是本机待传路径（§9 敏感列）：禁入日志/遥测，仓储层不外泄到任何打印面。
//! T-VIS-07：本队列为 HTTP 直连上传路径（v1 全量直连），不写 sync_outbox。

/// vision_uploads 投影行（id, photo_ref, file_path, status, attempts, last_error）。
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct UploadRow {
    pub id: String,
    pub photo_ref: Option<String>,
    pub status: String,
    pub attempts: i64,
    pub last_error: Option<String>,
}

/// 入队一条待传（status='queued'；id 由客户端生成的 UUID 传入；命中 idx_uploads_status）。
pub async fn enqueue_upload<'e, E>(
    executor: E,
    id: &str,
    photo_ref: Option<&str>,
    file_path: &str,
) -> Result<u64, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let res = sqlx::query(
        "INSERT INTO vision_uploads(id, photo_ref, file_path, status, created_at, updated_at) \
         VALUES(?,?,?,'queued', strftime('%Y-%m-%dT%H:%M:%fZ','now'), \
         strftime('%Y-%m-%dT%H:%M:%fZ','now'))",
    )
    .bind(id)
    .bind(photo_ref)
    .bind(file_path)
    .execute(executor)
    .await?;
    Ok(res.rows_affected())
}

/// 按 id 回读队列行（不存在返 None）。
pub async fn get_upload<'e, E>(executor: E, id: &str) -> Result<Option<UploadRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let row: Option<UploadRow> = sqlx::query_as(
        "SELECT id, photo_ref, status, attempts, last_error FROM vision_uploads WHERE id = ?",
    )
    .bind(id)
    .fetch_optional(executor)
    .await?;
    Ok(row)
}

/// 按状态列队列（按 created_at 升序；limit 截断；命中 idx_uploads_status）。
pub async fn list_by_status<'e, E>(
    executor: E,
    status: &str,
    limit: i64,
) -> Result<Vec<UploadRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let rows: Vec<UploadRow> = sqlx::query_as(
        "SELECT id, photo_ref, status, attempts, last_error FROM vision_uploads \
         WHERE status = ? ORDER BY created_at LIMIT ?",
    )
    .bind(status)
    .bind(limit)
    .fetch_all(executor)
    .await?;
    Ok(rows)
}

/// 状态迁移（queued→uploading→done|failed|canceled；updated_at 刷新；不存在返 0 行）。
/// 非法状态（如 'pending'）由 DB CHECK(status IN (...)) 拒绝，返回 sqlx::Error。
pub async fn transition_upload<'e, E>(
    executor: E,
    id: &str,
    status: &str,
) -> Result<u64, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let res = sqlx::query(
        "UPDATE vision_uploads SET status = ?, \
         updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id = ?",
    )
    .bind(status)
    .bind(id)
    .execute(executor)
    .await?;
    Ok(res.rows_affected())
}

/// 登记一次失败尝试（attempts+1 + last_error；与 failed 迁移配合使用）。
pub async fn mark_attempt<'e, E>(executor: E, id: &str, error: &str) -> Result<u64, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let res = sqlx::query(
        "UPDATE vision_uploads SET attempts = attempts + 1, last_error = ?, \
         updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id = ?",
    )
    .bind(error)
    .bind(id)
    .execute(executor)
    .await?;
    Ok(res.rows_affected())
}

/// 出队删除（终态 done/canceled 行硬删；幂等，不存在返 0 行）。
pub async fn remove_upload<'e, E>(executor: E, id: &str) -> Result<u64, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let res = sqlx::query("DELETE FROM vision_uploads WHERE id = ?")
        .bind(id)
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

    /// 入队（queued）→ queued 列表按 created_at 升序。
    #[tokio::test]
    async fn enqueue_then_list_queued_ordered() {
        let pool = pool().await;
        assert!(get_upload(&pool, "u1").await.unwrap().is_none());
        assert_eq!(
            enqueue_upload(&pool, "u1", Some("p1"), "D:/photos/a.jpg")
                .await
                .unwrap(),
            1
        );
        enqueue_upload(&pool, "u2", None, "D:/photos/b.jpg")
            .await
            .unwrap();
        let queued = list_by_status(&pool, "queued", 10).await.unwrap();
        assert_eq!(
            queued.iter().map(|u| u.id.as_str()).collect::<Vec<_>>(),
            vec!["u1", "u2"]
        );
        let row = get_upload(&pool, "u1").await.unwrap().unwrap();
        assert_eq!(row.status, "queued");
        assert_eq!(row.photo_ref.as_deref(), Some("p1"));
        assert_eq!(row.attempts, 0);
        // limit 截断 + 终态列表为空。
        assert_eq!(list_by_status(&pool, "queued", 1).await.unwrap().len(), 1);
        assert!(list_by_status(&pool, "done", 10).await.unwrap().is_empty());
    }

    /// 状态机全链：queued→uploading→done；failed attempts 递增后 canceled。
    #[tokio::test]
    async fn transition_chain_and_attempts() {
        let pool = pool().await;
        enqueue_upload(&pool, "u1", Some("p1"), "D:/photos/a.jpg")
            .await
            .unwrap();
        assert_eq!(
            transition_upload(&pool, "u1", "uploading").await.unwrap(),
            1
        );
        assert_eq!(mark_attempt(&pool, "u1", "net down").await.unwrap(), 1);
        // 失败后转 canceled（队列本地语义闭合）。
        assert_eq!(transition_upload(&pool, "u1", "failed").await.unwrap(), 1);
        assert_eq!(mark_attempt(&pool, "u1", "timeout").await.unwrap(), 1);
        assert_eq!(transition_upload(&pool, "u1", "canceled").await.unwrap(), 1);
        let row = get_upload(&pool, "u1").await.unwrap().unwrap();
        assert_eq!(row.status, "canceled");
        assert_eq!(row.attempts, 2);
        assert_eq!(row.last_error.as_deref(), Some("timeout"));
        // done 链：u2 一路到终态并出队。
        enqueue_upload(&pool, "u2", Some("p2"), "D:/photos/b.jpg")
            .await
            .unwrap();
        transition_upload(&pool, "u2", "uploading").await.unwrap();
        transition_upload(&pool, "u2", "done").await.unwrap();
        assert_eq!(remove_upload(&pool, "u2").await.unwrap(), 1);
        assert!(get_upload(&pool, "u2").await.unwrap().is_none());
        // 不存在 id：transition/attempts/remove 均 0 行。
        assert_eq!(transition_upload(&pool, "nope", "done").await.unwrap(), 0);
        assert_eq!(mark_attempt(&pool, "nope", "x").await.unwrap(), 0);
        assert_eq!(remove_upload(&pool, "nope").await.unwrap(), 0);
    }

    /// 非法状态（如 'pending'）被 DB CHECK 拒绝，行不变。
    #[tokio::test]
    async fn transition_rejects_unknown_status() {
        let pool = pool().await;
        enqueue_upload(&pool, "u1", Some("p1"), "D:/photos/a.jpg")
            .await
            .unwrap();
        assert!(transition_upload(&pool, "u1", "pending").await.is_err());
        let row = get_upload(&pool, "u1").await.unwrap().unwrap();
        assert_eq!(row.status, "queued");
        assert_eq!(row.attempts, 0);
    }
}

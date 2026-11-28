//! sync_outbox 仓储（§5.1 逐字表形）：本域写 WAL，与服务端投影同库同事务（§1.5 红线）。
//! client_seq 由调用方（同步编排器）维护本设备单调序号；payload=JSON 快照。
//! 重试预算：attempts 递增，8 次入 dead-letter（pushed=-1 约定待人工，M3-b 同步器兑现）。

/// 待推条目投影行。
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct OutboxEntry {
    pub id: i64,
    pub entity_type: String,
    pub entity_id: String,
    pub op: String,
    pub payload: Option<String>,
    pub client_seq: i64,
    pub base_cursor: Option<i64>,
    pub attempts: i64,
}

/// 入队一条写意图（§5.2 幂等键成分：entity_type/entity_id/op/payload_version/client_seq）。
/// op 仅允许 'upsert'/'delete'（DB CHECK 兜底）；返回自增 id。
pub async fn enqueue<'e, E>(
    executor: E,
    entity_type: &str,
    entity_id: &str,
    op: &str,
    payload: Option<&str>,
    client_seq: i64,
    base_cursor: Option<i64>,
) -> Result<i64, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO sync_outbox(entity_type, entity_id, op, payload, client_seq, base_cursor) \
         VALUES(?,?,?,?,?,?) RETURNING id",
    )
    .bind(entity_type)
    .bind(entity_id)
    .bind(op)
    .bind(payload)
    .bind(client_seq)
    .bind(base_cursor)
    .fetch_one(executor)
    .await?;
    Ok(id)
}

/// 取待推批次（pushed=0 按 id 升序；命中 idx_outbox_pending）。
pub async fn list_pending<'e, E>(executor: E, limit: i64) -> Result<Vec<OutboxEntry>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let rows: Vec<OutboxEntry> = sqlx::query_as(
        "SELECT id, entity_type, entity_id, op, payload, client_seq, base_cursor, attempts \
         FROM sync_outbox WHERE pushed = 0 ORDER BY id LIMIT ?",
    )
    .bind(limit)
    .fetch_all(executor)
    .await?;
    Ok(rows)
}

/// 标记已推（pushed=1，仅命中未推行；重复 mark 返回 0）；空 ids 直接返回 0
/// （占位符按数量生成，绝不拼值）。
pub async fn mark_pushed<'e, E>(executor: E, ids: &[i64]) -> Result<u64, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    if ids.is_empty() {
        return Ok(0);
    }
    let placeholders = vec!["?"; ids.len()].join(",");
    let sql =
        format!("UPDATE sync_outbox SET pushed = 1 WHERE pushed = 0 AND id IN ({placeholders})");
    let mut q = sqlx::query(&sql);
    for id in ids {
        q = q.bind(id);
    }
    let res = q.execute(executor).await?;
    Ok(res.rows_affected())
}

/// 登记一次失败尝试（attempts+1 + last_error；8 次入 dead-letter 由同步器判 pushed=-1）。
pub async fn mark_attempt<'e, E>(executor: E, id: i64, error: &str) -> Result<u64, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let res =
        sqlx::query("UPDATE sync_outbox SET attempts = attempts + 1, last_error = ? WHERE id = ?")
            .bind(error)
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

    /// enqueue 3 条→list_pending 升序只返回未推。
    #[tokio::test]
    async fn enqueue_then_list_pending_ordered() {
        let pool = pool().await;
        let i1 = enqueue(
            &pool,
            "media_item",
            "m1",
            "upsert",
            Some("{\"title\":\"Alpha\"}"),
            1,
            Some(0),
        )
        .await
        .unwrap();
        let i2 = enqueue(&pool, "media_item", "m2", "delete", None, 2, Some(10))
            .await
            .unwrap();
        let i3 = enqueue(
            &pool,
            "media_item",
            "m3",
            "upsert",
            Some("{\"title\":\"G\"}"),
            3,
            None,
        )
        .await
        .unwrap();
        assert!(i1 < i2 && i2 < i3);
        let pending = list_pending(&pool, 10).await.unwrap();
        assert_eq!(
            pending.iter().map(|p| p.id).collect::<Vec<_>>(),
            vec![i1, i2, i3]
        );
        assert_eq!(pending[1].op, "delete");
        assert_eq!(pending[1].payload, None);
        assert_eq!(pending[0].client_seq, 1);
        assert_eq!(pending[0].base_cursor, Some(0));
        assert_eq!(pending[0].attempts, 0);
        // limit 截断。
        assert_eq!(list_pending(&pool, 2).await.unwrap().len(), 2);
    }

    /// mark_pushed 后 pending 清空。
    #[tokio::test]
    async fn mark_pushed_clears_pending() {
        let pool = pool().await;
        let i1 = enqueue(&pool, "media_item", "m1", "upsert", Some("{}"), 1, None)
            .await
            .unwrap();
        let i2 = enqueue(&pool, "media_item", "m2", "upsert", Some("{}"), 2, None)
            .await
            .unwrap();
        assert_eq!(mark_pushed(&pool, &[i1]).await.unwrap(), 1);
        let pending = list_pending(&pool, 10).await.unwrap();
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].id, i2);
        assert_eq!(mark_pushed(&pool, &[i2]).await.unwrap(), 1);
        assert!(list_pending(&pool, 10).await.unwrap().is_empty());
        // 空 ids 不查库直接 0；重复 mark 不再命中（只动 pushed=0 的待推行）。
        assert_eq!(mark_pushed(&pool, &[]).await.unwrap(), 0);
        assert_eq!(mark_pushed(&pool, &[i1]).await.unwrap(), 0);
    }

    /// mark_attempt 递增 attempts 并落 last_error。
    #[tokio::test]
    async fn mark_attempt_increments() {
        let pool = pool().await;
        let id = enqueue(&pool, "media_item", "m1", "upsert", Some("{}"), 1, None)
            .await
            .unwrap();
        assert_eq!(mark_attempt(&pool, id, "net down").await.unwrap(), 1);
        assert_eq!(mark_attempt(&pool, id, "timeout").await.unwrap(), 1);
        let pending = list_pending(&pool, 10).await.unwrap();
        assert_eq!(pending[0].attempts, 2);
        let err: String = sqlx::query_scalar("SELECT last_error FROM sync_outbox WHERE id = ?")
            .bind(id)
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(err, "timeout");
        // 不存在 id：0 行。
        assert_eq!(mark_attempt(&pool, 999, "x").await.unwrap(), 0);
    }

    /// 非法 op（如 'merge'）触发 DB CHECK 报错。
    #[tokio::test]
    async fn enqueue_rejects_unknown_op() {
        let pool = pool().await;
        assert!(enqueue(&pool, "media_item", "m1", "merge", None, 1, None)
            .await
            .is_err());
        assert!(list_pending(&pool, 10).await.unwrap().is_empty());
    }
}

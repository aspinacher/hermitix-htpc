//! 双 outbox 仓储（03 卷 §4.6，迁移 0010）：review_outbox（LRN-E18 离线评级队列，单向 push）
//! 与 sync_outbox（§5.1 逐字复用：learn 业务写 WAL，同库同事务 §1.5 红线）双表合一。
//! LEARN-G13/D-LEARN-04：评级无幂等键、重复上报双写 review_log → review_outbox.batch_id
//! （客户端 UUIDv4，整批同值去重）+ attempts/last_error 重试预算（8 次后 pushed=-1 进 conflict_center 待人工）。
//! sync_outbox 与 media 范本逐字同构（entity_type CHECK upsert/delete、client_seq 单调、base_cursor 快照）；
//! v1 learn 实体未注册服务端 push 名单（LEARN-G11）→ 本地堆积带 base_cursor，注册 + ADR-LRN-01 后一次性回放。
//! 全部函数泛型 Executor：调用方可传 &pool 或 &mut tx，兑现 P1 同库同事务红线。

// ====== review_outbox（LRN-E18；PK=INTEGER AUTOINCREMENT，与其它 TEXT PK 表不同） ======

/// review_outbox 待推行投影（created_at 由 DB DEFAULT TXT_NOW 生成，不入投影）。
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct ReviewOutboxRow {
    pub id: i64,
    pub card_id: String,
    /// 四档评级 0..3（DB CHECK 兜底）。
    pub grade: i64,
    /// 客户端本地 SM-2 计算值（服务端 recompute 终态校准的对账输入）。
    pub client_computed_ease: i64,
    pub client_computed_interval_days: i64,
    pub client_computed_due_at: String,
    pub graded_at: String,
    /// 客户端 UUIDv4（§5.2 幂等键；重发同值整批去重）。
    pub batch_id: String,
    /// 0=待推 / 1=已推 / -1=死信待人工（8 次后）。
    pub pushed: i64,
    pub attempts: i64,
    pub last_error: Option<String>,
}

/// 入队参（评级即时生效后的本地 push 意图；SM-2 三列=客户端计算值快照）。
#[derive(Debug, Clone, PartialEq)]
pub struct ReviewEnqueue {
    pub card_id: String,
    pub grade: i64,
    pub client_computed_ease: i64,
    pub client_computed_interval_days: i64,
    pub client_computed_due_at: String,
    pub graded_at: String,
    pub batch_id: String,
}

/// 入队一条评级意图（RETURNING 自增 id；batch_id 由调用方生成 UUIDv4 传入）。
pub async fn enqueue<'e, E>(executor: E, entry: &ReviewEnqueue) -> Result<i64, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO review_outbox(card_id, grade, client_computed_ease, \
         client_computed_interval_days, client_computed_due_at, graded_at, batch_id) \
         VALUES(?,?,?,?,?,?,?) RETURNING id",
    )
    .bind(&entry.card_id)
    .bind(entry.grade)
    .bind(entry.client_computed_ease)
    .bind(entry.client_computed_interval_days)
    .bind(&entry.client_computed_due_at)
    .bind(&entry.graded_at)
    .bind(&entry.batch_id)
    .fetch_one(executor)
    .await?;
    Ok(id)
}

/// 按 id 回读（不存在返 None）。
pub async fn get<'e, E>(executor: E, id: i64) -> Result<Option<ReviewOutboxRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    const SQL: &str = "SELECT id, card_id, grade, client_computed_ease, \
         client_computed_interval_days, client_computed_due_at, graded_at, batch_id, \
         pushed, attempts, last_error FROM review_outbox WHERE id = ?";
    let row: Option<ReviewOutboxRow> = sqlx::query_as(SQL)
        .bind(id)
        .fetch_optional(executor)
        .await?;
    Ok(row)
}

/// 取待推批次（命中 idx_ro_pending 部分索引：pushed=0 按 id 升序；limit 截断）。
pub async fn list_pending<'e, E>(
    executor: E,
    limit: i64,
) -> Result<Vec<ReviewOutboxRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    const SQL: &str = "SELECT id, card_id, grade, client_computed_ease, \
         client_computed_interval_days, client_computed_due_at, graded_at, batch_id, \
         pushed, attempts, last_error FROM review_outbox \
         WHERE pushed = 0 ORDER BY id LIMIT ?";
    let rows: Vec<ReviewOutboxRow> = sqlx::query_as(SQL).bind(limit).fetch_all(executor).await?;
    Ok(rows)
}

/// 标记已推（仅命中未推行；重复 mark 返 0；死信行不命中）。
pub async fn mark_pushed<'e, E>(executor: E, id: i64) -> Result<u64, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let res = sqlx::query("UPDATE review_outbox SET pushed = 1 WHERE id = ? AND pushed = 0")
        .bind(id)
        .execute(executor)
        .await?;
    Ok(res.rows_affected())
}

/// 登记一次失败尝试（attempts+1 + last_error；8 次后由同步器判 dead_letter）。
pub async fn mark_attempt<'e, E>(executor: E, id: i64, error: &str) -> Result<u64, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let res = sqlx::query(
        "UPDATE review_outbox SET attempts = attempts + 1, last_error = ? WHERE id = ?",
    )
    .bind(error)
    .bind(id)
    .execute(executor)
    .await?;
    Ok(res.rows_affected())
}

/// 死信（pushed=-1 进 conflict_center 待人工；§5.2 重试预算 8 次后由同步器调用；幂等）。
pub async fn dead_letter<'e, E>(executor: E, id: i64) -> Result<u64, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let res = sqlx::query("UPDATE review_outbox SET pushed = -1 WHERE id = ? AND pushed = 0")
        .bind(id)
        .execute(executor)
        .await?;
    Ok(res.rows_affected())
}

// ====== sync_outbox（§5.1 逐字复用：learn 业务写 WAL） ======

/// sync_outbox 待推条目投影（media 范本同构；created_at DEFAULT TXT_NOW 不入投影）。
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
pub async fn append<'e, E>(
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

/// 取待推批次（命中 idx_outbox_pending：pushed=0 按 id 升序；limit 截断）。
pub async fn list_pending_entries<'e, E>(
    executor: E,
    limit: i64,
) -> Result<Vec<OutboxEntry>, sqlx::Error>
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

/// 标记已推（仅命中未推行；重复 mark 返回 0；空 ids 直接返回 0，
/// 占位符按数量生成，绝不拼值）。
pub async fn mark_entries_pushed<'e, E>(executor: E, ids: &[i64]) -> Result<u64, sqlx::Error>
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
pub async fn mark_entry_attempt<'e, E>(
    executor: E,
    id: i64,
    error: &str,
) -> Result<u64, sqlx::Error>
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

    fn entry(card_id: &str, grade: i64, batch_id: &str) -> ReviewEnqueue {
        ReviewEnqueue {
            card_id: card_id.into(),
            grade,
            client_computed_ease: 260,
            client_computed_interval_days: 1,
            client_computed_due_at: "2026-11-02T00:00:00.000Z".into(),
            graded_at: "2026-11-01T10:00:00.000Z".into(),
            batch_id: batch_id.into(),
        }
    }

    /// review_outbox：enqueue→list_pending 升序→mark_pushed 清空 + 客户端计算值 roundtrip。
    #[tokio::test]
    async fn review_outbox_push_lifecycle() {
        let pool = pool().await;
        assert!(get(&pool, 999).await.unwrap().is_none());
        let i1 = enqueue(&pool, &entry("k1", 3, "b-1")).await.unwrap();
        let i2 = enqueue(&pool, &entry("k2", 1, "b-1")).await.unwrap();
        let i3 = enqueue(&pool, &entry("k3", 0, "b-2")).await.unwrap();
        assert!(i1 < i2 && i2 < i3, "AUTOINCREMENT 单调");
        let pending = list_pending(&pool, 10).await.unwrap();
        assert_eq!(
            pending.iter().map(|p| p.id).collect::<Vec<_>>(),
            vec![i1, i2, i3]
        );
        assert_eq!(pending[0].client_computed_ease, 260);
        assert_eq!(
            pending[0].client_computed_due_at,
            "2026-11-02T00:00:00.000Z"
        );
        assert_eq!(pending[0].batch_id, "b-1");
        assert_eq!(pending[0].pushed, 0);
        // limit 截断。
        assert_eq!(list_pending(&pool, 2).await.unwrap().len(), 2);
        // mark_pushed：i1 已推后 pending 前移；重复 mark 返 0。
        assert_eq!(mark_pushed(&pool, i1).await.unwrap(), 1);
        assert_eq!(mark_pushed(&pool, i1).await.unwrap(), 0);
        let rest = list_pending(&pool, 10).await.unwrap();
        assert_eq!(rest.len(), 2);
        assert_eq!(rest[0].id, i2);
        assert_eq!(get(&pool, i1).await.unwrap().unwrap().pushed, 1);
        // 不存在 id：mark 系列返 0。
        assert_eq!(mark_attempt(&pool, 999, "x").await.unwrap(), 0);
        assert_eq!(dead_letter(&pool, 999).await.unwrap(), 0);
    }

    /// review_outbox：attempts 递增 + 8 次预算后死信（pushed=-1 不在 pending、不可再推）。
    #[tokio::test]
    async fn review_outbox_retry_budget_and_dead_letter() {
        let pool = pool().await;
        let id = enqueue(&pool, &entry("k1", 2, "b-1")).await.unwrap();
        for i in 1..=8 {
            assert_eq!(
                mark_attempt(&pool, id, &format!("net down #{i}"))
                    .await
                    .unwrap(),
                1
            );
        }
        let row = get(&pool, id).await.unwrap().unwrap();
        assert_eq!(row.attempts, 8);
        assert_eq!(row.last_error.as_deref(), Some("net down #8"));
        // 8 次后进 conflict_center：pushed=-1，pending 不再含该行。
        assert_eq!(dead_letter(&pool, id).await.unwrap(), 1);
        assert!(list_pending(&pool, 10).await.unwrap().is_empty());
        let dead = get(&pool, id).await.unwrap().unwrap();
        assert_eq!(dead.pushed, -1);
        // 死信行不可再标已推。
        assert_eq!(mark_pushed(&pool, id).await.unwrap(), 0);
        // 重复死信幂等（pushed=0 前提不再满足返 0）。
        assert_eq!(dead_letter(&pool, id).await.unwrap(), 0);
        // grade 越界被 DB CHECK(0..3) 拒收。
        assert!(enqueue(&pool, &entry("k9", 4, "b-9")).await.is_err());
        assert!(list_pending(&pool, 10).await.unwrap().is_empty());
    }

    /// sync_outbox（§5.1 范本同构）：enqueue→list_pending→mark_pushed/mark_attempt 全链 + 非法 op 拒收。
    #[tokio::test]
    async fn sync_outbox_entry_lifecycle() {
        let pool = pool().await;
        let i1 = append(
            &pool,
            "deck",
            "d1",
            "upsert",
            Some("{\"name\":\"卡组一\"}"),
            1,
            Some(0),
        )
        .await
        .unwrap();
        let i2 = append(&pool, "card", "k1", "delete", None, 2, Some(0))
            .await
            .unwrap();
        let i3 = append(
            &pool,
            "review_log",
            "r1",
            "upsert",
            Some("{\"grade\":3}"),
            3,
            None,
        )
        .await
        .unwrap();
        assert!(i1 < i2 && i2 < i3);
        let pending = list_pending_entries(&pool, 10).await.unwrap();
        assert_eq!(
            pending.iter().map(|p| p.id).collect::<Vec<_>>(),
            vec![i1, i2, i3]
        );
        assert_eq!(pending[1].op, "delete");
        assert_eq!(pending[1].payload, None);
        assert_eq!(pending[0].base_cursor, Some(0));
        assert_eq!(pending[0].client_seq, 1);
        // mark_pushed 批量（占位符按数量生成，绝不拼值）。
        assert_eq!(mark_entries_pushed(&pool, &[i1, i2]).await.unwrap(), 2);
        assert_eq!(mark_entries_pushed(&pool, &[i1]).await.unwrap(), 0);
        assert_eq!(mark_entries_pushed(&pool, &[]).await.unwrap(), 0);
        let rest = list_pending_entries(&pool, 10).await.unwrap();
        assert_eq!(rest.len(), 1);
        assert_eq!(rest[0].id, i3);
        // mark_attempt：attempts 递增 + last_error。
        assert_eq!(mark_entry_attempt(&pool, i3, "timeout").await.unwrap(), 1);
        assert_eq!(
            list_pending_entries(&pool, 10).await.unwrap()[0].attempts,
            1
        );
        // 非法 op（如 'merge'）触发 DB CHECK 报错。
        assert!(append(&pool, "deck", "d9", "merge", None, 9, None)
            .await
            .is_err());
        assert_eq!(list_pending_entries(&pool, 10).await.unwrap().len(), 1);
    }
}

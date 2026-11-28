//! review_log 仓储（03 卷 §4.6，迁移 0010；LRN-E15）：本地只追加表 + push 对账与统计唯一真相。
//! **只 INSERT 不 UPDATE/DELETE**（无 updated_at/deleted 列，P3 例外/架构不变式③）：
//! 本模块只提供 append/list 两类函数，无任何更新/删除函数（编译期佐证=无入口即无越权写）。
//! prev_*/next_*/source/batch_id=LEARN-G19 调度快照与 G13 批次凭据：重连后与服务端 recompute
//! 终态比对收敛（差异率 >5% 触发 Sm2 金样回归）。
//! 全部函数泛型 Executor：调用方可传 &pool 或 &mut tx（append 与 review_outbox 追加同事务，§1.5 红线）。

/// review_log 行（created_at 由 DB DEFAULT TXT_NOW 生成，不入投影）。
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct ReviewLogRow {
    pub id: String,
    pub card_id: String,
    pub user_id: String,
    /// 四档评级 0..3（DB CHECK 兜底；Sm2.java:24-49 1:1 复刻）。
    pub grade: i64,
    pub elapsed_ms: Option<i64>,
    /// LEARN-G19 调度快照（对账可回溯）。
    pub prev_ease: Option<i64>,
    pub prev_interval_days: Option<i64>,
    pub next_ease: Option<i64>,
    pub next_interval_days: Option<i64>,
    pub due_at: Option<String>,
    /// LEARN-G12：服务端 LocalDateTime 无时区 → 按「部署时区」假设归一化，差值 >5min 提示。
    pub reviewed_at: String,
    /// client|server（DB DEFAULT 'client'）。
    pub source: String,
    /// 上报批次（LEARN-G13 幂等去重键；NULL=未入批）。
    pub batch_id: Option<String>,
}

/// 追加一条复习记录（INSERT only；幂等键=调用方生成的 id）。
/// 与 review_outbox::enqueue 的追加同事务由调用方组合（P1 同库同事务）。
pub async fn append<'e, E>(executor: E, row: &ReviewLogRow) -> Result<u64, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let res = sqlx::query(
        "INSERT INTO review_log(id, card_id, user_id, grade, elapsed_ms, prev_ease, \
         prev_interval_days, next_ease, next_interval_days, due_at, reviewed_at, source, \
         batch_id) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?)",
    )
    .bind(&row.id)
    .bind(&row.card_id)
    .bind(&row.user_id)
    .bind(row.grade)
    .bind(row.elapsed_ms)
    .bind(row.prev_ease)
    .bind(row.prev_interval_days)
    .bind(row.next_ease)
    .bind(row.next_interval_days)
    .bind(row.due_at.as_deref())
    .bind(&row.reviewed_at)
    .bind(&row.source)
    .bind(row.batch_id.as_deref())
    .execute(executor)
    .await?;
    Ok(res.rows_affected())
}

/// 全列回读（单 id；不存在返 None）。
pub async fn get<'e, E>(executor: E, id: &str) -> Result<Option<ReviewLogRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    const SQL: &str = "SELECT id, card_id, user_id, grade, elapsed_ms, prev_ease, \
         prev_interval_days, next_ease, next_interval_days, due_at, reviewed_at, source, \
         batch_id FROM review_log WHERE id = ?";
    let row: Option<ReviewLogRow> = sqlx::query_as(SQL)
        .bind(id)
        .fetch_optional(executor)
        .await?;
    Ok(row)
}

/// 卡的复习历史（命中 idx_rl_card；按 reviewed_at 升序=对账回溯时间线）。
pub async fn list_by_card<'e, E>(
    executor: E,
    card_id: &str,
) -> Result<Vec<ReviewLogRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    const SQL: &str = "SELECT id, card_id, user_id, grade, elapsed_ms, prev_ease, \
         prev_interval_days, next_ease, next_interval_days, due_at, reviewed_at, source, \
         batch_id FROM review_log WHERE card_id = ? ORDER BY reviewed_at";
    let rows: Vec<ReviewLogRow> = sqlx::query_as(SQL)
        .bind(card_id)
        .fetch_all(executor)
        .await?;
    Ok(rows)
}

/// 用户的复习流水（命中 idx_rl_user；reviewed_at 倒序=stats 本地聚合入口；
/// 服务端 days 硬编码 7、仅 (day,reviews,correct) 三列，LEARN-G05/14 兜底；limit 截断）。
pub async fn list_by_user<'e, E>(
    executor: E,
    user_id: &str,
    limit: i64,
) -> Result<Vec<ReviewLogRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    const SQL: &str = "SELECT id, card_id, user_id, grade, elapsed_ms, prev_ease, \
         prev_interval_days, next_ease, next_interval_days, due_at, reviewed_at, source, \
         batch_id FROM review_log WHERE user_id = ? ORDER BY reviewed_at DESC LIMIT ?";
    let rows: Vec<ReviewLogRow> = sqlx::query_as(SQL)
        .bind(user_id)
        .bind(limit)
        .fetch_all(executor)
        .await?;
    Ok(rows)
}

/// 按批次回查（命中 idx_rl_batch 部分索引：batch_id 非空才索引；重推去重比对，G13/D-LEARN-04）。
pub async fn list_by_batch<'e, E>(
    executor: E,
    batch_id: &str,
) -> Result<Vec<ReviewLogRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    const SQL: &str = "SELECT id, card_id, user_id, grade, elapsed_ms, prev_ease, \
         prev_interval_days, next_ease, next_interval_days, due_at, reviewed_at, source, \
         batch_id FROM review_log WHERE batch_id = ? ORDER BY reviewed_at";
    let rows: Vec<ReviewLogRow> = sqlx::query_as(SQL)
        .bind(batch_id)
        .fetch_all(executor)
        .await?;
    Ok(rows)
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

    fn log(
        id: &str,
        card_id: &str,
        reviewed_at: &str,
        grade: i64,
        batch: Option<&str>,
    ) -> ReviewLogRow {
        ReviewLogRow {
            id: id.into(),
            card_id: card_id.into(),
            user_id: "u1".into(),
            grade,
            elapsed_ms: Some(4200),
            // LEARN-G19 调度快照：评级前后 ease/interval 对账可回溯。
            prev_ease: Some(250),
            prev_interval_days: Some(0),
            next_ease: Some(260),
            next_interval_days: Some(1),
            due_at: Some("2026-11-02T00:00:00.000Z".into()),
            reviewed_at: reviewed_at.into(),
            source: "client".into(),
            batch_id: batch.map(Into::into),
        }
    }

    /// append→list_by_card 升序 + list_by_user 倒序 + 快照列 roundtrip。
    #[tokio::test]
    async fn append_then_list_orders() {
        let pool = pool().await;
        assert!(get(&pool, "r1").await.unwrap().is_none());
        let r1 = log("r1", "k1", "2026-11-01T10:00:00.000Z", 3, Some("b-1"));
        let r2 = log("r2", "k1", "2026-11-01T18:00:00.000Z", 1, Some("b-1"));
        let r3 = log("r3", "k2", "2026-11-02T09:00:00.000Z", 2, None);
        assert_eq!(append(&pool, &r1).await.unwrap(), 1);
        assert_eq!(append(&pool, &r2).await.unwrap(), 1);
        assert_eq!(append(&pool, &r3).await.unwrap(), 1);
        // 全列 roundtrip（只追加=写入即终态）。
        let back = get(&pool, "r1").await.unwrap().expect("应读到");
        assert_eq!(back, r1);
        assert_eq!(back.prev_ease, Some(250));
        assert_eq!(back.next_interval_days, Some(1));
        // 卡历史升序（对账时间线）。
        let by_card = list_by_card(&pool, "k1").await.unwrap();
        assert_eq!(
            by_card.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(),
            vec!["r1", "r2"]
        );
        // 用户流水倒序（stats 本地聚合）+ limit 截断。
        let by_user = list_by_user(&pool, "u1", 10).await.unwrap();
        assert_eq!(
            by_user.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(),
            vec!["r3", "r2", "r1"]
        );
        assert_eq!(list_by_user(&pool, "u1", 2).await.unwrap().len(), 2);
        assert!(list_by_card(&pool, "ghost").await.unwrap().is_empty());
        assert!(list_by_user(&pool, "ghost", 10).await.unwrap().is_empty());
    }

    /// grade 越界被 DB CHECK(0..3) 拒收（负例 8 种之一）；行不落库、表不受损。
    #[tokio::test]
    async fn append_rejects_out_of_range_grade() {
        let pool = pool().await;
        let mut bad = log("r9", "k1", "2026-11-01T10:00:00.000Z", 4, None);
        bad.grade = 4;
        assert!(append(&pool, &bad).await.is_err());
        assert!(get(&pool, "r9").await.unwrap().is_none());
        let mut neg = log("r8", "k1", "2026-11-01T11:00:00.000Z", -1, None);
        neg.grade = -1;
        assert!(append(&pool, &neg).await.is_err());
        assert!(list_by_card(&pool, "k1").await.unwrap().is_empty());
        assert_eq!(crate::db::quick_check(&pool).await.unwrap(), "ok");
    }

    /// batch_id 回查（idx_rl_batch 重推去重比对）+ source 闭集拒收 + 同批多卡对账。
    #[tokio::test]
    async fn batch_lookup_and_source_guard() {
        let pool = pool().await;
        append(
            &pool,
            &log("r1", "k1", "2026-11-01T10:00:00.000Z", 3, Some("b-1")),
        )
        .await
        .unwrap();
        append(
            &pool,
            &log("r2", "k2", "2026-11-01T10:05:00.000Z", 2, Some("b-1")),
        )
        .await
        .unwrap();
        append(&pool, &log("r3", "k3", "2026-11-01T11:00:00.000Z", 1, None))
            .await
            .unwrap();
        // 同批两条按 reviewed_at 升序（重推去重比对输入）。
        let batch = list_by_batch(&pool, "b-1").await.unwrap();
        assert_eq!(
            batch.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(),
            vec!["r1", "r2"]
        );
        assert!(list_by_batch(&pool, "ghost").await.unwrap().is_empty());
        // source 非法值被 DB CHECK 闭集拒收。
        let mut bad = log("r9", "k1", "2026-11-01T12:00:00.000Z", 3, None);
        bad.source = "import".into();
        assert!(append(&pool, &bad).await.is_err());
        // 只追加口径：重复 reviewed_at 亦可并存（无唯一键挤压、无删除函数）。
        append(
            &pool,
            &log("r4", "k1", "2026-11-01T10:00:00.000Z", 0, Some("b-1")),
        )
        .await
        .unwrap();
        assert_eq!(list_by_batch(&pool, "b-1").await.unwrap().len(), 3);
        assert_eq!(list_by_card(&pool, "k1").await.unwrap().len(), 2);
    }
}

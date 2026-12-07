// learn deck repository (rule-22 split)

/// deck 镜像行（created_at/updated_at 由 DB 自管，不入投影）。
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct DeckRow {
    pub id: String,
    /// owner（G16 修复后属主校验全量；共享成员走 deck_member）。
    pub user_id: String,
    pub name: String,
    /// V2 ADD COLUMN。
    pub description: Option<String>,
    pub visibility: String,
    pub server_rev: i64,
    pub deleted: bool,
    pub deleted_at: Option<String>,
}

const DECK_HEAD: &str = "INSERT INTO deck(id, user_id, name, description, visibility, \
     server_rev, deleted, deleted_at, updated_at) VALUES";

/// 单行 8 个业务列占位（updated_at 走 strftime TXT_NOW）；按行数重复生成，绝不拼值。
const DECK_ROW: &str = "(?,?,?,?,?,?,?,?, strftime('%Y-%m-%dT%H:%M:%fZ','now'))";

const DECK_TAIL: &str = " \
     ON CONFLICT(id) DO UPDATE SET \
     user_id = excluded.user_id, name = excluded.name, \
     description = excluded.description, visibility = excluded.visibility, \
     server_rev = excluded.server_rev, deleted = excluded.deleted, \
     deleted_at = excluded.deleted_at, updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now')";

/// 整批镜像 upsert（服务端刷新语义，created_at 不动，二次执行幂等）。
pub async fn upsert_decks<'e, E>(executor: E, rows: &[DeckRow]) -> Result<u64, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    if rows.is_empty() {
        return Ok(0);
    }
    let mut sql = String::from(DECK_HEAD);
    sql.push(' ');
    sql.push_str(DECK_ROW);
    for _ in 1..rows.len() {
        sql.push(',');
        sql.push_str(DECK_ROW);
    }
    sql.push_str(DECK_TAIL);
    let mut q = sqlx::query(&sql);
    for r in rows {
        q = q
            .bind(&r.id)
            .bind(&r.user_id)
            .bind(&r.name)
            .bind(r.description.as_deref())
            .bind(&r.visibility)
            .bind(r.server_rev)
            .bind(r.deleted)
            .bind(r.deleted_at.as_deref());
    }
    let res = q.execute(executor).await?;
    Ok(res.rows_affected())
}

/// 全列回读（单 id；不存在返 None）。
pub async fn get_deck<'e, E>(executor: E, id: &str) -> Result<Option<DeckRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    const SQL: &str = "SELECT id, user_id, name, description, visibility, server_rev, \
         deleted, deleted_at FROM deck WHERE id = ?";
    let row: Option<DeckRow> = sqlx::query_as(SQL)
        .bind(id)
        .fetch_optional(executor)
        .await?;
    Ok(row)
}

/// 我的卡组（命中 idx_deck_user；排 deleted；updated_at 倒序=服务端全量无分页兜底）。
pub async fn list_decks_by_user<'e, E>(
    executor: E,
    user_id: &str,
) -> Result<Vec<DeckRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    const SQL: &str = "SELECT id, user_id, name, description, visibility, server_rev, \
         deleted, deleted_at FROM deck \
         WHERE user_id = ? AND deleted = 0 ORDER BY updated_at DESC";
    let rows: Vec<DeckRow> = sqlx::query_as(SQL)
        .bind(user_id)
        .fetch_all(executor)
        .await?;
    Ok(rows)
}

/// 本地 tombstone（仅命中存活行；幂等，重复删返 0；仅 UI 层兜底，D-LEARN-03）。
pub async fn tombstone_deck<'e, E>(executor: E, id: &str) -> Result<u64, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let res = sqlx::query(
        "UPDATE deck SET deleted = 1, deleted_at = strftime('%Y-%m-%dT%H:%M:%fZ','now'), \
         updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id = ? AND deleted = 0",
    )
    .bind(id)
    .execute(executor)
    .await?;
    Ok(res.rows_affected())
}

// ====== card（LRN-E14；本地 SM-2 写列 + 服务端终态校准） ======

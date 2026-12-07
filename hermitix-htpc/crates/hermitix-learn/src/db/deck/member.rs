// learn deck_member repository (rule-22 split)

/// deck_member 镜像行（created_at/updated_at 由 DB 自管，不入投影）。
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct DeckMemberRow {
    pub id: String,
    pub deck_id: String,
    pub user_id: String,
    /// owner|editor|viewer（DB CHECK 闭集；恰好 1 owner 由服务端不变式保证）。
    pub role: String,
    /// invited|active|removed（DB DEFAULT 'invited'）。
    pub status: String,
    pub invited_by: Option<String>,
    pub share_code: Option<String>,
    pub server_rev: i64,
}

const DM_HEAD: &str = "INSERT INTO deck_member(id, deck_id, user_id, role, status, \
     invited_by, share_code, server_rev, updated_at) VALUES";

/// 单行 8 个业务列占位（updated_at 走 strftime TXT_NOW）；按行数重复生成，绝不拼值。
const DM_ROW: &str = "(?,?,?,?,?,?,?,?, strftime('%Y-%m-%dT%H:%M:%fZ','now'))";

const DM_TAIL: &str = " \
     ON CONFLICT(id) DO UPDATE SET \
     deck_id = excluded.deck_id, user_id = excluded.user_id, role = excluded.role, \
     status = excluded.status, invited_by = excluded.invited_by, \
     share_code = excluded.share_code, server_rev = excluded.server_rev, \
     updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now')";

/// 整批镜像 upsert（服务端刷新语义，created_at 不动，二次执行幂等）。
pub async fn upsert_deck_members<'e, E>(
    executor: E,
    rows: &[DeckMemberRow],
) -> Result<u64, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    if rows.is_empty() {
        return Ok(0);
    }
    let mut sql = String::from(DM_HEAD);
    sql.push(' ');
    sql.push_str(DM_ROW);
    for _ in 1..rows.len() {
        sql.push(',');
        sql.push_str(DM_ROW);
    }
    sql.push_str(DM_TAIL);
    let mut q = sqlx::query(&sql);
    for r in rows {
        q = q
            .bind(&r.id)
            .bind(&r.deck_id)
            .bind(&r.user_id)
            .bind(&r.role)
            .bind(&r.status)
            .bind(r.invited_by.as_deref())
            .bind(r.share_code.as_deref())
            .bind(r.server_rev);
    }
    let res = q.execute(executor).await?;
    Ok(res.rows_affected())
}

/// 全列回读（单 id；不存在返 None）。
pub async fn get_deck_member<'e, E>(
    executor: E,
    id: &str,
) -> Result<Option<DeckMemberRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    const SQL: &str = "SELECT id, deck_id, user_id, role, status, invited_by, share_code, \
         server_rev FROM deck_member WHERE id = ?";
    let row: Option<DeckMemberRow> = sqlx::query_as(SQL)
        .bind(id)
        .fetch_optional(executor)
        .await?;
    Ok(row)
}

/// 卡组成员册（按 deck_id 过滤；显式错开 updated_at 后按 updated_at 倒序）。
pub async fn list_members_by_deck<'e, E>(
    executor: E,
    deck_id: &str,
) -> Result<Vec<DeckMemberRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    const SQL: &str = "SELECT id, deck_id, user_id, role, status, invited_by, share_code, \
         server_rev FROM deck_member WHERE deck_id = ? ORDER BY updated_at DESC";
    let rows: Vec<DeckMemberRow> = sqlx::query_as(SQL)
        .bind(deck_id)
        .fetch_all(executor)
        .await?;
    Ok(rows)
}

/// 入组码查卡组（命中 idx_dm_code 部分索引：share_code 非空才建索引）。
pub async fn list_members_by_share_code<'e, E>(
    executor: E,
    share_code: &str,
) -> Result<Vec<DeckMemberRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    const SQL: &str = "SELECT id, deck_id, user_id, role, status, invited_by, share_code, \
         server_rev FROM deck_member WHERE share_code = ?";
    let rows: Vec<DeckMemberRow> = sqlx::query_as(SQL)
        .bind(share_code)
        .fetch_all(executor)
        .await?;
    Ok(rows)
}

/// 摘成员（硬删联结；幂等，不存在返 0 行；服务端 removed 语义由镜像 upsert 收敛）。
pub async fn unlink_deck_member<'e, E>(
    executor: E,
    deck_id: &str,
    user_id: &str,
) -> Result<u64, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let res = sqlx::query("DELETE FROM deck_member WHERE deck_id = ? AND user_id = ?")
        .bind(deck_id)
        .bind(user_id)
        .execute(executor)
        .await?;
    Ok(res.rows_affected())
}

// ====== card_deck_link（LRN-E21；卡片挂课时 0..1：一卡可挂多课时；uk_cdl 幂等锚） ======

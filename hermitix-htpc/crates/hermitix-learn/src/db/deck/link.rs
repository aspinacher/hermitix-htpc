// learn card_deck_link repository (rule-22 split)

/// card_deck_link 镜像行（created_at/updated_at 由 DB 自管，不入投影）。
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct CardDeckLinkRow {
    pub id: String,
    pub card_id: String,
    pub lesson_id: String,
    pub sort_index: i64,
    pub server_rev: i64,
}

const CDL_HEAD: &str = "INSERT INTO card_deck_link(id, card_id, lesson_id, sort_index, \
     server_rev, updated_at) VALUES";

/// 单行 5 个业务列占位（updated_at 走 strftime TXT_NOW）；按行数重复生成，绝不拼值。
const CDL_ROW: &str = "(?,?,?,?,?, strftime('%Y-%m-%dT%H:%M:%fZ','now'))";

const CDL_TAIL: &str = " \
     ON CONFLICT(id) DO UPDATE SET \
     card_id = excluded.card_id, lesson_id = excluded.lesson_id, \
     sort_index = excluded.sort_index, server_rev = excluded.server_rev, \
     updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now')";

/// 整批镜像 upsert（服务端刷新语义，created_at 不动，二次执行幂等）。
pub async fn upsert_card_deck_links<'e, E>(
    executor: E,
    rows: &[CardDeckLinkRow],
) -> Result<u64, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    if rows.is_empty() {
        return Ok(0);
    }
    let mut sql = String::from(CDL_HEAD);
    sql.push(' ');
    sql.push_str(CDL_ROW);
    for _ in 1..rows.len() {
        sql.push(',');
        sql.push_str(CDL_ROW);
    }
    sql.push_str(CDL_TAIL);
    let mut q = sqlx::query(&sql);
    for r in rows {
        q = q
            .bind(&r.id)
            .bind(&r.card_id)
            .bind(&r.lesson_id)
            .bind(r.sort_index)
            .bind(r.server_rev);
    }
    let res = q.execute(executor).await?;
    Ok(res.rows_affected())
}

/// 全列回读（单 id；不存在返 None）。
pub async fn get_card_deck_link<'e, E>(
    executor: E,
    id: &str,
) -> Result<Option<CardDeckLinkRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    const SQL: &str = "SELECT id, card_id, lesson_id, sort_index, server_rev \
         FROM card_deck_link WHERE id = ?";
    let row: Option<CardDeckLinkRow> = sqlx::query_as(SQL)
        .bind(id)
        .fetch_optional(executor)
        .await?;
    Ok(row)
}

/// 卡的挂靠课时清单（按 card_id 过滤；lesson_id 排序）。
pub async fn list_links_by_card<'e, E>(
    executor: E,
    card_id: &str,
) -> Result<Vec<CardDeckLinkRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    const SQL: &str = "SELECT id, card_id, lesson_id, sort_index, server_rev \
         FROM card_deck_link WHERE card_id = ? ORDER BY lesson_id";
    let rows: Vec<CardDeckLinkRow> = sqlx::query_as(SQL)
        .bind(card_id)
        .fetch_all(executor)
        .await?;
    Ok(rows)
}

/// 课时的挂卡清单（命中 idx_cdl_lesson；按 sort_index 升序）。
pub async fn list_links_by_lesson<'e, E>(
    executor: E,
    lesson_id: &str,
) -> Result<Vec<CardDeckLinkRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    const SQL: &str = "SELECT id, card_id, lesson_id, sort_index, server_rev \
         FROM card_deck_link WHERE lesson_id = ? ORDER BY sort_index";
    let rows: Vec<CardDeckLinkRow> = sqlx::query_as(SQL)
        .bind(lesson_id)
        .fetch_all(executor)
        .await?;
    Ok(rows)
}

/// 摘挂靠（硬删联结；幂等，不存在返 0 行；与 card.lesson_id 冗余快照并存，以本表为准）。
pub async fn unlink_card_deck_link<'e, E>(
    executor: E,
    card_id: &str,
    lesson_id: &str,
) -> Result<u64, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let res = sqlx::query("DELETE FROM card_deck_link WHERE card_id = ? AND lesson_id = ?")
        .bind(card_id)
        .bind(lesson_id)
        .execute(executor)
        .await?;
    Ok(res.rows_affected())
}

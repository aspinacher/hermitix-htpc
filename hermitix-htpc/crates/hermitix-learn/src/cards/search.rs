// learn cards search (rule-22 split)
#[allow(unused_imports)]
use super::types::*;
#[allow(unused_imports)]
use crate::client::LearnError;
#[allow(unused_imports)]
use crate::db::deck::{self, CardRow};
#[allow(unused_imports)]
use crate::decks::db_err;
#[allow(unused_imports)]
use sqlx::SqlitePool;

/// LIKE 通配符转义（`%`/`_`/`\` 按字面匹配；search 前置，SQL 侧 ESCAPE '\'）。
pub fn escape_like(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' | '%' | '_' => {
                out.push('\\');
                out.push(c);
            }
            _ => out.push(c),
        }
    }
    out
}

/// 本地搜索（镜像库 front/back 模糊；tags_json 禁作过滤键 P4——不搜 payload）。
/// cap=200；排除 tombstone；updated_at 倒序稳定快照。
pub async fn search(
    pool: &SqlitePool,
    user_id: &str,
    keyword: &str,
) -> Result<Vec<CardRow>, LearnError> {
    if keyword.trim().is_empty() {
        return Ok(Vec::new());
    }
    let pattern = format!("%{}%", escape_like(keyword.trim()));
    let sql = format!(
        "SELECT {CARD_COLUMNS} FROM card \
         WHERE user_id = ? AND deleted = 0 \
         AND (front LIKE ? ESCAPE '\\' OR back LIKE ? ESCAPE '\\') \
         ORDER BY updated_at DESC, id LIMIT ?"
    );
    let rows: Vec<CardRow> = sqlx::query_as(&sql)
        .bind(user_id)
        .bind(&pattern)
        .bind(&pattern)
        .bind(LIST_CAP as i64)
        .fetch_all(pool)
        .await
        .map_err(db_err)?;
    Ok(rows)
}

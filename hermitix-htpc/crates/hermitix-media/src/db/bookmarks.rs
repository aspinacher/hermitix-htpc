//! 位置型书签仓储（㊱轮 · Q-P17d）：**用户手动位置书签**本地缓存。
//!
//! 口径（原型 media.detail「书签」Tab + 1318 行实现锚点）：
//! - 本表与 `media_marks`（**片头片尾跳过点**）**不是同一实体** → 两表并存，禁混用；
//! - **纯本地**（服务端无对应端点/专表；原型明写「本地存储形态待补」→ 先落本地形态）；
//! - 同一媒体**多条**书签，按 `position_secs` 升序；`title` 可空（未命名 → 展示「用户书签」）。

use sqlx::sqlite::SqliteRow;
use sqlx::{Executor, Row, Sqlite};

/// 位置型书签行（`media_bookmarks` 全列）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BookmarkRow {
    pub id: i64,
    pub media_id: String,
    pub position_secs: i64,
    /// 标题（None=未命名）。
    pub title: Option<String>,
    /// 创建时间（ISO-8601 UTC 字符串）。
    pub created_at: String,
}

/// 新增书签（返回自增 id；标题 None=未命名）。
pub async fn add_bookmark<'e, E>(
    executor: E,
    media_id: &str,
    position_secs: i64,
    title: Option<&str>,
) -> Result<i64, sqlx::Error>
where
    E: 'e + Executor<'e, Database = Sqlite>,
{
    let res = sqlx::query(
        "INSERT INTO media_bookmarks(media_id, position_secs, title, created_at) \
         VALUES(?,?,?, strftime('%Y-%m-%dT%H:%M:%fZ','now'))",
    )
    .bind(media_id)
    .bind(position_secs)
    .bind(title)
    .execute(executor)
    .await?;
    Ok(res.last_insert_rowid())
}

/// 读某媒体的全部书签（按位置升序；同位置按 id 升序 → 稳定序）。
pub async fn list_bookmarks<'e, E>(
    executor: E,
    media_id: &str,
) -> Result<Vec<BookmarkRow>, sqlx::Error>
where
    E: 'e + Executor<'e, Database = Sqlite>,
{
    let rows = sqlx::query(
        "SELECT id, media_id, position_secs, title, created_at FROM media_bookmarks \
         WHERE media_id = ? ORDER BY position_secs ASC, id ASC",
    )
    .bind(media_id)
    .fetch_all(executor)
    .await?;
    Ok(rows.into_iter().map(bookmark_from_row).collect())
}

/// 删书签（按 id；返回是否删到行 → 0 = 不存在，幂等）。
pub async fn delete_bookmark<'e, E>(executor: E, id: i64) -> Result<u64, sqlx::Error>
where
    E: 'e + Executor<'e, Database = Sqlite>,
{
    let res = sqlx::query("DELETE FROM media_bookmarks WHERE id = ?")
        .bind(id)
        .execute(executor)
        .await?;
    Ok(res.rows_affected())
}

/// 行映射（私有）。
fn bookmark_from_row(row: SqliteRow) -> BookmarkRow {
    BookmarkRow {
        id: row.get("id"),
        media_id: row.get("media_id"),
        position_secs: row.get("position_secs"),
        title: row.get("title"),
        created_at: row.get("created_at"),
    }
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

    /// 正例：新增 → 读回（位置/标题/媒体隔离）。
    #[tokio::test]
    async fn add_then_list_roundtrip() {
        let pool = pool().await;
        let id = add_bookmark(&pool, "m1", 4928, Some("沙虫初现"))
            .await
            .unwrap();
        assert!(id > 0, "新增应返回自增 id");
        let list = list_bookmarks(&pool, "m1").await.unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].position_secs, 4928);
        assert_eq!(list[0].title.as_deref(), Some("沙虫初现"));
        // 媒体隔离：另一媒体读不到。
        assert!(list_bookmarks(&pool, "m2").await.unwrap().is_empty());
    }

    /// 正例：未命名书签（title=NULL）→ 展示「用户书签」（读回 None，禁空串冒充命名）。
    #[tokio::test]
    async fn unnamed_bookmark_keeps_null_title() {
        let pool = pool().await;
        add_bookmark(&pool, "m1", 10, None).await.unwrap();
        let list = list_bookmarks(&pool, "m1").await.unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].title, None, "未命名应保持 None（禁空串冒充）");
    }

    /// 正例：同一媒体多条 → 按位置升序（稳定序）。
    #[tokio::test]
    async fn multiple_bookmarks_are_position_ordered() {
        let pool = pool().await;
        add_bookmark(&pool, "m1", 300, None).await.unwrap();
        add_bookmark(&pool, "m1", 100, None).await.unwrap();
        add_bookmark(&pool, "m1", 200, None).await.unwrap();
        let list = list_bookmarks(&pool, "m1").await.unwrap();
        let positions: Vec<i64> = list.iter().map(|item| item.position_secs).collect();
        assert_eq!(positions, vec![100, 200, 300]);
    }

    /// 反例：删除不存在 id → 0 行（幂等，禁报错）。
    #[tokio::test]
    async fn deleting_missing_bookmark_affects_no_row() {
        let pool = pool().await;
        assert_eq!(delete_bookmark(&pool, 999).await.unwrap(), 0);
        let id = add_bookmark(&pool, "m1", 5, None).await.unwrap();
        assert_eq!(delete_bookmark(&pool, id).await.unwrap(), 1);
        assert!(list_bookmarks(&pool, "m1").await.unwrap().is_empty());
    }
}

//! book_wants 想读清单仓储（03 卷 §4.4，迁移 0009）：BOO-24 本地表（想读端点 planned、
//! 服务端先行，T-BOO-04）→ **本地优先、不同步、不入 outbox**。
//! PK(user_id, book_id)=本库唯一复合主键（与「书无重复实体、不建第二唯一约束」不冲突：
//! 想读是用户侧意图清单，(user_id,book_id) 判重与其语义天然一致，add 幂等 DO NOTHING）。
//! user_id 列 DB 默认 'local'（单机兜底身份；服务端想读端点落地后随 ADR 归一 user_id）。
//! 全部函数泛型 Executor：调用方可传 &pool 或 &mut tx，兑现 P1 同库同事务红线。

/// book_wants 行（created_at/updated_at 由 DB TXT_NOW 自管；created_at 入投影供倒序）。
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct WantRow {
    pub user_id: String,
    pub book_id: String,
    pub created_at: Option<String>,
}

const SELECT_COLS: &str = "SELECT user_id, book_id, created_at FROM book_wants";

/// 想读（幂等判重：PK(user_id,book_id) 冲突静默 DO NOTHING，返 1=新想读 / 0=已存在）。
pub async fn add_want<'e, E>(executor: E, user_id: &str, book_id: &str) -> Result<u64, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let res = sqlx::query(
        "INSERT INTO book_wants(user_id, book_id) VALUES(?,?) \
         ON CONFLICT(user_id, book_id) DO NOTHING",
    )
    .bind(user_id)
    .bind(book_id)
    .execute(executor)
    .await?;
    Ok(res.rows_affected())
}

/// 取消想读（返删除行数；幂等，不存在返 0）。
pub async fn remove_want<'e, E>(
    executor: E,
    user_id: &str,
    book_id: &str,
) -> Result<u64, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let res = sqlx::query("DELETE FROM book_wants WHERE user_id = ? AND book_id = ?")
        .bind(user_id)
        .bind(book_id)
        .execute(executor)
        .await?;
    Ok(res.rows_affected())
}

/// 判重（user_id × book_id 是否已想读）。
pub async fn is_want<'e, E>(executor: E, user_id: &str, book_id: &str) -> Result<bool, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let n: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM book_wants WHERE user_id = ? AND book_id = ?")
            .bind(user_id)
            .bind(book_id)
            .fetch_one(executor)
            .await?;
    Ok(n > 0)
}

/// 想读清单（created_at 倒序 + book_id 保序；最新想读在前）。
pub async fn list_by_user<'e, E>(executor: E, user_id: &str) -> Result<Vec<WantRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let rows: Vec<WantRow> = sqlx::query_as(&format!(
        "{SELECT_COLS} WHERE user_id = ? ORDER BY created_at DESC, book_id"
    ))
    .bind(user_id)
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

    /// add 幂等判重：首次 1 行、重复 0 行；is_want/list 倒序 + remove 收敛 + user 隔离。
    #[tokio::test]
    async fn want_add_is_idempotent() {
        let pool = pool().await;
        assert!(!is_want(&pool, "u1", "b1").await.unwrap());
        assert_eq!(add_want(&pool, "u1", "b1").await.unwrap(), 1);
        assert_eq!(
            add_want(&pool, "u1", "b1").await.unwrap(),
            0,
            "重复想读静默"
        );
        assert!(is_want(&pool, "u1", "b1").await.unwrap());
        assert_eq!(add_want(&pool, "u1", "b2").await.unwrap(), 1);
        // 同书不同 user → 两行（PK 按 user_id 判重，不跨用户）。
        assert_eq!(add_want(&pool, "u2", "b1").await.unwrap(), 1);
        // 显式 stamp 固定倒序（TXT_NOW 同毫秒时 book_id tiebreak 会改变先后，bookmarks.rs 同款口径）。
        sqlx::query(
            "UPDATE book_wants SET created_at = '2026-10-01T00:00:00.000Z' \
             WHERE user_id = 'u1' AND book_id = 'b1'",
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "UPDATE book_wants SET created_at = '2026-10-02T00:00:00.000Z' \
             WHERE user_id = 'u1' AND book_id = 'b2'",
        )
        .execute(&pool)
        .await
        .unwrap();
        let rows = list_by_user(&pool, "u1").await.unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(
            rows.iter().map(|w| w.book_id.as_str()).collect::<Vec<_>>(),
            vec!["b2", "b1"],
            "created_at 倒序"
        );
        assert!(rows.iter().all(|w| w.created_at.is_some()));
        // remove 幂等 + 用户隔离。
        assert_eq!(remove_want(&pool, "u1", "b1").await.unwrap(), 1);
        assert_eq!(remove_want(&pool, "u1", "b1").await.unwrap(), 0);
        assert!(!is_want(&pool, "u1", "b1").await.unwrap());
        assert!(is_want(&pool, "u2", "b1").await.unwrap(), "不动他人行");
        assert_eq!(list_by_user(&pool, "u1").await.unwrap().len(), 1);
        assert!(list_by_user(&pool, "u3").await.unwrap().is_empty());
        // user_id 列默认 'local'（单机兜底身份，语句级省列）。
        let res = sqlx::query("INSERT INTO book_wants(book_id) VALUES('b9')")
            .execute(&pool)
            .await
            .unwrap();
        assert_eq!(res.rows_affected(), 1);
        assert!(is_want(&pool, "local", "b9").await.unwrap());
        assert_eq!(crate::db::quick_check(&pool).await.unwrap(), "ok");
    }
}

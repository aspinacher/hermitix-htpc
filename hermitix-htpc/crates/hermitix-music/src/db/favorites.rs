//! music_favorites 收藏仓储（03 卷 §4.3，迁移 0008）：写模型 per-user 镜像 + 判重幂等。
//! favoriteTime 查询带出态落 `favorited_at`（服务端 favorite_time 镜像，收藏查询兜底按本列倒序）；
//! PK(user_id,track_id) 与 countByUser 判重语义一致（POST 重复收藏静默）→ add 走
//! ON CONFLICT DO NOTHING：第二次收藏同一曲目返 0 行（仓储语义静默，非报错）。
//! D-MUS-01：收藏写模型本身带 user_id；同步实体（入 outbox，ADR 前登记实体之一）。
//! 全部函数泛型 Executor：调用方可传 &pool 或 &mut tx，兑现 P1 同库同事务红线。

/// music_favorites 镜像行（created_at/updated_at 由 DB TXT_NOW 自管，不入投影）。
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct FavoriteRow {
    pub user_id: String,
    pub track_id: String,
    /// 服务端 favorite_time 镜像（收藏查询兜底按本列倒序）。
    pub favorited_at: String,
}

const SELECT_COLS: &str = "SELECT user_id, track_id, favorited_at FROM music_favorites";

/// 收藏清单（命中 idx_music_fav_list：user_id + favorited_at 倒序；最新收藏在前）。
pub async fn list_by_user<'e, E>(
    executor: E,
    user_id: &str,
) -> Result<Vec<FavoriteRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let rows: Vec<FavoriteRow> = sqlx::query_as(&format!(
        "{SELECT_COLS} WHERE user_id = ? ORDER BY favorited_at DESC"
    ))
    .bind(user_id)
    .fetch_all(executor)
    .await?;
    Ok(rows)
}

/// 判重（user_id × track_id 是否已收藏）。
pub async fn is_favorite<'e, E>(
    executor: E,
    user_id: &str,
    track_id: &str,
) -> Result<bool, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let n: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM music_favorites WHERE user_id = ? AND track_id = ?",
    )
    .bind(user_id)
    .bind(track_id)
    .fetch_one(executor)
    .await?;
    Ok(n > 0)
}

/// 收藏（幂等判重：PK(user_id,track_id) 冲突静默 DO NOTHING，返 1=新收藏 / 0=已存在）。
/// favorited_at 由调用方传服务端镜像值（缺失场景传本地 now 串亦可）。
pub async fn add<'e, E>(
    executor: E,
    user_id: &str,
    track_id: &str,
    favorited_at: &str,
) -> Result<u64, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let res = sqlx::query(
        "INSERT INTO music_favorites(user_id, track_id, favorited_at) VALUES(?,?,?) \
         ON CONFLICT(user_id, track_id) DO NOTHING",
    )
    .bind(user_id)
    .bind(track_id)
    .bind(favorited_at)
    .execute(executor)
    .await?;
    Ok(res.rows_affected())
}

/// 取消收藏（返删除行数；幂等，不存在返 0）。
pub async fn remove<'e, E>(executor: E, user_id: &str, track_id: &str) -> Result<u64, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let res = sqlx::query("DELETE FROM music_favorites WHERE user_id = ? AND track_id = ?")
        .bind(user_id)
        .bind(track_id)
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

    /// add 幂等判重：首次 1 行、重复 0 行；is_favorite/list 倒序 + remove 收敛。
    #[tokio::test]
    async fn favorite_add_is_idempotent() {
        let pool = pool().await;
        assert!(!is_favorite(&pool, "u1", "t1").await.unwrap());
        assert_eq!(
            add(&pool, "u1", "t1", "2026-11-01T10:00:00.000Z")
                .await
                .unwrap(),
            1
        );
        assert!(is_favorite(&pool, "u1", "t1").await.unwrap());
        // 重复收藏：PK 冲突静默（仓储语义），返 0 行而非报错。
        assert_eq!(
            add(&pool, "u1", "t1", "2026-11-01T11:00:00.000Z")
                .await
                .unwrap(),
            0
        );
        let rows = list_by_user(&pool, "u1").await.unwrap();
        assert_eq!(rows.len(), 1);
        // favorited_at 保持首次值（DO NOTHING 不覆写）。
        assert_eq!(rows[0].favorited_at, "2026-11-01T10:00:00.000Z");
        // 另一曲目 + favorited_at 倒序。
        assert_eq!(
            add(&pool, "u1", "t2", "2026-11-01T12:00:00.000Z")
                .await
                .unwrap(),
            1
        );
        let two = list_by_user(&pool, "u1").await.unwrap();
        assert_eq!(two[0].track_id, "t2");
        assert_eq!(two[1].track_id, "t1");
        // remove 幂等。
        assert_eq!(remove(&pool, "u1", "t1").await.unwrap(), 1);
        assert_eq!(remove(&pool, "u1", "t1").await.unwrap(), 0);
        assert!(!is_favorite(&pool, "u1", "t1").await.unwrap());
        assert_eq!(list_by_user(&pool, "u1").await.unwrap().len(), 1);
        assert!(list_by_user(&pool, "u2").await.unwrap().is_empty());
    }
}

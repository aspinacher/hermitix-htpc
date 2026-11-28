//! media_marks 仓储（MED-25 降级链）：片头片尾跳过点本地缓存。
//! 每影片一行：手动跳过点（auto_detected=0）优先，服务端章节标记（auto_detected=1）兜底。

/// 跳过点行（media_marks 全列）。
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct MediaMark {
    pub media_id: String,
    pub intro_secs: Option<i64>,
    pub outro_secs: Option<i64>,
    /// 1=来自服务端章节标记（intro_start/end）；0=用户手动设置。
    pub auto_detected: bool,
    pub updated_at: String,
}

/// 按 media_id 读跳过点（不存在返回 None）。
pub async fn get_mark<'e, E>(executor: E, media_id: &str) -> Result<Option<MediaMark>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let row: Option<MediaMark> = sqlx::query_as(
        "SELECT media_id, intro_secs, outro_secs, auto_detected, updated_at \
                        FROM media_marks WHERE media_id = ?",
    )
    .bind(media_id)
    .fetch_optional(executor)
    .await?;
    Ok(row)
}

/// 写入/覆写跳过点（MED-25 降级存储 upsert，updated_at 刷新为 now）。
pub async fn set_mark<'e, E>(
    executor: E,
    media_id: &str,
    intro_secs: Option<i64>,
    outro_secs: Option<i64>,
    auto_detected: bool,
) -> Result<u64, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let res = sqlx::query(
        "INSERT INTO media_marks(media_id, intro_secs, outro_secs, auto_detected, updated_at) \
         VALUES(?,?,?,?, strftime('%Y-%m-%dT%H:%M:%fZ','now')) \
         ON CONFLICT(media_id) DO UPDATE SET \
         intro_secs = excluded.intro_secs, outro_secs = excluded.outro_secs, \
         auto_detected = excluded.auto_detected, \
         updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now')",
    )
    .bind(media_id)
    .bind(intro_secs)
    .bind(outro_secs)
    .bind(auto_detected)
    .execute(executor)
    .await?;
    Ok(res.rows_affected())
}

/// 删除跳过点（返回是否删到行）。
pub async fn clear_mark<'e, E>(executor: E, media_id: &str) -> Result<u64, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let res = sqlx::query("DELETE FROM media_marks WHERE media_id = ?")
        .bind(media_id)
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

    /// set→get 往返：含 None 列与 auto_detected 0/1 两态。
    #[tokio::test]
    async fn set_get_roundtrip_with_nullable_columns() {
        let pool = pool().await;
        assert!(get_mark(&pool, "m1").await.unwrap().is_none());
        // 仅设 outro、intro 为 NULL、手动档。
        set_mark(&pool, "m1", None, Some(180), false).await.unwrap();
        let got = get_mark(&pool, "m1").await.unwrap().unwrap();
        assert_eq!(got.intro_secs, None);
        assert_eq!(got.outro_secs, Some(180));
        assert!(!got.auto_detected);
        // 服务端章节档覆写。
        set_mark(&pool, "m1", Some(90), Some(180), true)
            .await
            .unwrap();
        let got2 = get_mark(&pool, "m1").await.unwrap().unwrap();
        assert_eq!(got2.intro_secs, Some(90));
        assert!(got2.auto_detected);
    }

    /// set 覆写 + clear 后 None。
    #[tokio::test]
    async fn set_overwrites_then_clear() {
        let pool = pool().await;
        set_mark(&pool, "m1", Some(30), None, false).await.unwrap();
        set_mark(&pool, "m1", Some(45), Some(120), false)
            .await
            .unwrap();
        let got = get_mark(&pool, "m1").await.unwrap().unwrap();
        assert_eq!(got.intro_secs, Some(45));
        assert_eq!(got.outro_secs, Some(120));
        assert_eq!(clear_mark(&pool, "m1").await.unwrap(), 1);
        assert!(get_mark(&pool, "m1").await.unwrap().is_none());
        // 重复 clear 不影响。
        assert_eq!(clear_mark(&pool, "m1").await.unwrap(), 0);
    }
}

//! hermitix-media db 模块：media.db 本地全缓存层（ADR-002 客户端数据层）。
//! 2026-11-26 14:26 裁决：本地 SQLite 全缓存化，服务端 MySQL+S3=唯一真相；
//! 本模块只做服务端投影的本地读模型 + outbox 写前日志（§5.1 同库同事务红线）。
//! 全部仓储函数泛型 Executor：调用方可在 pool.begin() 后传 &mut tx，兑现 P1 同库同事务。

pub mod bookmarks;
pub mod categories;
pub mod items;
pub mod marks;
pub mod outbox;
pub mod playback_outbox;
pub mod transcode;

use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use sqlx::SqlitePool;

/// 连接 media.db（双形态：`sqlite::memory:` 内存 / 文件路径；create_if_missing
/// 允许首次建库——批次 C-1 app MediaBridge 按 Profile 建 `<profile>/cache/media.db`）。
/// 客户端约定 max_connections=4，单库无并发写压力。
pub async fn connect(url: &str) -> Result<SqlitePool, sqlx::Error> {
    let options: SqliteConnectOptions = url.parse()?;
    SqlitePoolOptions::new()
        .max_connections(4)
        .connect_with(options.create_if_missing(true))
        .await
}

/// 文件路径直连（批次 C-1 app 媒体桥）：不经 URL 解析——Windows 路径反斜杠/
/// 非 ASCII 段（Profile 目录可含中文名）零转义负担；create_if_missing 允许首次建库。
/// connect() 的 URL 形态保留给测试与内存场景，两条路径同策略同池参。
pub async fn connect_file(path: &std::path::Path) -> Result<SqlitePool, sqlx::Error> {
    let options = SqliteConnectOptions::new()
        .filename(path)
        .create_if_missing(true);
    SqlitePoolOptions::new()
        .max_connections(4)
        .connect_with(options)
        .await
}

/// 跑迁移（幂等：CREATE ... IF NOT EXISTS；sqlx migrate 二次执行为 no-op）。
/// sqlx 自维护 `_sqlx_migrations` 表，但 §4 共同件口径以 PRAGMA user_version 为权威，
/// 故迁移后由应用层显式置位，并回写 schema_version 可读镜像行。
pub async fn run_migrations(pool: &SqlitePool) -> Result<(), sqlx::migrate::MigrateError> {
    sqlx::migrate!("./migrations/sqlite").run(pool).await?;
    let version: i64 = sqlx::query_scalar("SELECT COALESCE(MAX(version), 0) FROM _sqlx_migrations")
        .fetch_one(pool)
        .await?;
    // PRAGMA 不接受参数绑定；version 取自本仓迁移清单最大值（整数，无注入面）。
    sqlx::query(&format!("PRAGMA user_version = {version}"))
        .execute(pool)
        .await?;
    set_schema_mirror(
        pool,
        version,
        "media 0001_init + 0002_sync_state + 0003_playback_outbox + 0004_bookmarks",
    )
    .await?;
    Ok(())
}

/// SQLite 完整性快检（正常返回 "ok"）。
pub async fn quick_check<'e, E>(executor: E) -> Result<String, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    sqlx::query_scalar("PRAGMA quick_check")
        .fetch_one(executor)
        .await
}

/// 读 schema_version 可读镜像行（db_name, version）。
pub async fn get_schema_mirror<'e, E>(executor: E) -> Result<Option<(String, i64)>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let row: Option<(String, i64)> =
        sqlx::query_as("SELECT db_name, version FROM schema_version WHERE db_name = 'media'")
            .fetch_optional(executor)
            .await?;
    Ok(row)
}

/// UPSERT schema_version 镜像行（db_name 固定 'media'）。
pub async fn set_schema_mirror<'e, E>(
    executor: E,
    version: i64,
    note: &str,
) -> Result<(), sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    sqlx::query(
        "INSERT INTO schema_version(db_name, version, applied_at, note) \
         VALUES('media', ?, strftime('%Y-%m-%dT%H:%M:%fZ','now'), ?) \
         ON CONFLICT(db_name) DO UPDATE SET \
         version = excluded.version, applied_at = excluded.applied_at, note = excluded.note",
    )
    .bind(version)
    .bind(note)
    .execute(executor)
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn pool() -> SqlitePool {
        connect("sqlite::memory:").await.unwrap()
    }

    /// 迁移幂等：二次执行为 no-op，表结构不炸。
    #[tokio::test]
    async fn migrations_are_idempotent() {
        let pool = pool().await;
        run_migrations(&pool).await.unwrap();
        run_migrations(&pool).await.unwrap();
        assert_eq!(quick_check(&pool).await.unwrap(), "ok");
    }

    /// schema_version 镜像 roundtrip：迁移自动写入（0001~0004 → version 4），set 可覆写。
    #[tokio::test]
    async fn schema_mirror_roundtrip() {
        let pool = pool().await;
        run_migrations(&pool).await.unwrap();
        let (db, version) = get_schema_mirror(&pool).await.unwrap().unwrap();
        assert_eq!(db, "media");
        assert_eq!(version, 4);
        set_schema_mirror(&pool, 5, "media 0005_later")
            .await
            .unwrap();
        let (_, version2) = get_schema_mirror(&pool).await.unwrap().unwrap();
        assert_eq!(version2, 5);
        assert_eq!(quick_check(&pool).await.unwrap(), "ok");
    }
}

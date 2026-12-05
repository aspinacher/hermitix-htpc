//! hermitix-vision db 模块：vision.db 本地全缓存层（M4-a，ADR-002 客户端数据层）。
//! 2026-11-26 14:26 裁决：本地 SQLite 全缓存化，服务端 MySQL+S3=唯一真相；
//! 本模块只做服务端投影的本地读模型（含 VIS-35 软删三列本地镜像）。
//! 与 media.db 两差异点：①photos 带软删三列 deleted/deleted_at/purge_after（VIS-35 回收站）；
//! ②EXIF 六列 camera/lens/iso/aperture/shutter/gps 由客户端本地解析写入（服务端不承载，T-VIS-04）。
//! T-VIS-07：vision 实体未注册服务端同步名单，sync_outbox 零生产者（表在、无业务代码）。
//! 全部仓储函数泛型 Executor：调用方可在 pool.begin() 后传 &mut tx，兑现 P1 同库同事务。

pub mod albums;
pub mod annotations;
pub mod categories;
pub mod photos;
pub mod tags;
pub mod uploads;

use sqlx::sqlite::SqlitePoolOptions;
use sqlx::SqlitePool;

/// 连接 vision.db（客户端约定 max_connections=4，单库无并发写压力）。
pub async fn connect(url: &str) -> Result<SqlitePool, sqlx::Error> {
    SqlitePoolOptions::new()
        .max_connections(4)
        .connect(url)
        .await
}

/// 文件路径直连（2026-12-05 图片域 app 时间线桥；book/media 同款范式）：
/// 不经 URL 解析——Windows 路径反斜杠/非 ASCII 段（Profile 目录可含中文名）
/// 零转义负担；create_if_missing 允许首次建库。connect() 的 URL 形态保留给
/// 测试与内存场景，两条路径同策略同池参。
pub async fn connect_file(path: &std::path::Path) -> Result<SqlitePool, sqlx::Error> {
    let options = sqlx::sqlite::SqliteConnectOptions::new()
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
    set_schema_mirror(pool, version, "vision 0001_init").await?;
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
        sqlx::query_as("SELECT db_name, version FROM schema_version WHERE db_name = 'vision'")
            .fetch_optional(executor)
            .await?;
    Ok(row)
}

/// UPSERT schema_version 镜像行（db_name 固定 'vision'）。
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
         VALUES('vision', ?, strftime('%Y-%m-%dT%H:%M:%fZ','now'), ?) \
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
        let uv: i64 = sqlx::query_scalar("PRAGMA user_version")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(uv, 1);
    }

    /// schema_version 镜像 roundtrip：迁移自动写入（0001 → version 1），set 可覆写。
    #[tokio::test]
    async fn schema_mirror_roundtrip() {
        let pool = pool().await;
        run_migrations(&pool).await.unwrap();
        let (db, version) = get_schema_mirror(&pool).await.unwrap().unwrap();
        assert_eq!(db, "vision");
        assert_eq!(version, 1);
        set_schema_mirror(&pool, 2, "vision 0002_later")
            .await
            .unwrap();
        let (_, version2) = get_schema_mirror(&pool).await.unwrap().unwrap();
        assert_eq!(version2, 2);
        assert_eq!(quick_check(&pool).await.unwrap(), "ok");
    }
}

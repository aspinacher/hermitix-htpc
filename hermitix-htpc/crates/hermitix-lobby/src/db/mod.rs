//! hermitix-lobby db 模块：客户端 SQLite 数据层（ADR-002）：连接、迁移与基础仓储。
pub mod conflicts;
pub mod games_ui;
pub mod library;
pub mod profiles;

use sqlx::sqlite::SqlitePoolOptions;
use sqlx::SqlitePool;

pub async fn connect(url: &str) -> Result<SqlitePool, sqlx::Error> {
    SqlitePoolOptions::new()
        .max_connections(4)
        .connect(url)
        .await
}

pub async fn run_migrations(pool: &SqlitePool) -> Result<(), sqlx::migrate::MigrateError> {
    sqlx::migrate!("./migrations/sqlite").run(pool).await
}

/// 读取设置项（app_settings 键值表）。
pub async fn get_setting(pool: &SqlitePool, key: &str) -> Result<Option<String>, sqlx::Error> {
    let row: Option<(String,)> = sqlx::query_as("SELECT value FROM app_settings WHERE key = ?")
        .bind(key)
        .fetch_optional(pool)
        .await?;
    Ok(row.map(|r| r.0))
}

/// 写入设置项（UPSERT）。
pub async fn set_setting(pool: &SqlitePool, key: &str, value: &str) -> Result<(), sqlx::Error> {
    sqlx::query("INSERT INTO app_settings(key, value) VALUES(?, ?) ON CONFLICT(key) DO UPDATE SET value = excluded.value")
        .bind(key)
        .bind(value)
        .execute(pool)
        .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn settings_roundtrip_and_upsert() {
        let pool = SqlitePoolOptions::new()
            .connect("sqlite::memory:")
            .await
            .unwrap();
        run_migrations(&pool).await.unwrap();
        assert_eq!(get_setting(&pool, "server_url").await.unwrap(), None);
        set_setting(&pool, "server_url", "http://a").await.unwrap();
        assert_eq!(
            get_setting(&pool, "server_url").await.unwrap().as_deref(),
            Some("http://a")
        );
        set_setting(&pool, "server_url", "http://b").await.unwrap();
        assert_eq!(
            get_setting(&pool, "server_url").await.unwrap().as_deref(),
            Some("http://b")
        );
    }
}

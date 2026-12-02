//! hermitix-learn db 模块：learn.db 本地缓存层（M5-a，ADR-002 客户端数据层；03 卷 §4.6 迁移 0010）。
//! 全表定位（§4.6 定位声明 + 14:26 裁决）：learn.db 全表 = 缓存镜像 / 本地优先表，服务端
//! MySQL（learn-plugin）+ S3 为唯一真相；SQLite 只存 object_key/封面 thumb key（I2，二进制走 S3）。
//! SM-2 权威位口径（v1.1 终签）：`card` 的 ease/interval_days/due_at/lapses/last_grade/last_reviewed_at
//! 为本地计算写入列（评级即时生效、UI 零等待），重连后服务端 recompute 终态覆盖本地镜像（收敛校准）；
//! ease 整型百分值×100（250=2.50，禁 REAL）；SM-2 状态派生不落库。
//! `server_rev/server_updated_at` 两列 = 对账预留（V2 ADD COLUMN 落地后回填），当前恒 0/NULL、不写假值（D-LEARN-03/G10）。
//! LMS 13 张镜像表（course~answer）v1 只拉不写、不进 outbox（T-LEARN-05，端点落地=ADR-LRN-01 后开写）；
//! v1 唯一可写面 = 记忆卡族（deck/card/review_log/review_outbox/deck_member/card_deck_link）。
//! `review_log` 只追加（无 updated_at/deleted 列、仓储层无更新/删除函数，P3 例外）；`review_outbox`
//! 以 batch_id（客户端 UUIDv4）+ attempts/last_error 重试预算兑现 LEARN-G13 幂等去重（8 次后 pushed=-1 待人工）。
//! 不建 items 视图（域稿 §L3.2 无 learn 投影实体）；不建第二份 sync_state（LRN-E19 落 meta.db scope='learn'）。
//! 跨库引用一律带库别名 `learn.course`（§1.2 重名铁律）；question.answer_json 缓存但不渲染
//! （服务端 graded 前脱敏 + 本地 UI 双防）；options_json/response_json/tags_json = payload 禁作过滤键。
//! 全部仓储函数泛型 Executor：调用方可在 pool.begin() 后传 &mut tx，兑现 P1 同库同事务红线。

pub mod assignment;
pub mod course;
pub mod deck;
pub mod enrollment;
pub mod exam;
pub mod outbox;
pub mod review;

use sqlx::sqlite::SqlitePoolOptions;
use sqlx::SqlitePool;

/// 连接 learn.db（客户端约定 max_connections=4，单库无并发写压力）。
pub async fn connect(url: &str) -> Result<SqlitePool, sqlx::Error> {
    SqlitePoolOptions::new()
        .max_connections(4)
        .connect(url)
        .await
}

/// 文件路径直连（批次 RT-11 app 学习桥；镜像 C-1 media `db::connect_file`）：
/// 不经 URL 解析——Windows 路径反斜杠/非 ASCII 段（Profile 目录可含中文名）
/// 零转义负担；create_if_missing 允许首次建库。connect() 的 URL 形态保留给
/// 测试与内存场景，两条路径同池参（max_connections=4）。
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
    set_schema_mirror(pool, version, "learn 0001_init").await?;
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
        sqlx::query_as("SELECT db_name, version FROM schema_version WHERE db_name = 'learn'")
            .fetch_optional(executor)
            .await?;
    Ok(row)
}

/// UPSERT schema_version 镜像行（db_name 固定 'learn'）。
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
         VALUES('learn', ?, strftime('%Y-%m-%dT%H:%M:%fZ','now'), ?) \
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

    /// 迁移幂等：二次执行为 no-op，表结构不炸；user_version=1（全局台账 0010）。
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

    /// connect_file 直连文件库（批次 RT-11 app 学习桥缓存库）：政策目录临时文件
    /// + 迁移 + 快检 ok；非 ASCII 文件名同样可建（Windows 路径不走 URL 转义，
    /// 镜像 book M7-c 同款回归）。
    #[tokio::test]
    async fn connect_file_builds_and_migrates_file_db() {
        let dir = tempfile::tempdir_in(hermitix_core::tmp::unique("learn-connect-file"))
            .expect("tempdir in policy dir");
        let path = dir.path().join("缓存-学习.db");
        let pool = connect_file(&path).await.expect("connect_file");
        run_migrations(&pool).await.expect("migrate");
        assert_eq!(quick_check(&pool).await.unwrap(), "ok");
        assert!(path.exists(), "文件库应落盘");
    }

    /// schema_version 镜像 roundtrip：迁移自动写入（0001 → version 1），set 可覆写。
    #[tokio::test]
    async fn schema_mirror_roundtrip() {
        let pool = pool().await;
        run_migrations(&pool).await.unwrap();
        let (db, version) = get_schema_mirror(&pool).await.unwrap().unwrap();
        assert_eq!(db, "learn");
        assert_eq!(version, 1);
        set_schema_mirror(&pool, 2, "learn 0002_later")
            .await
            .unwrap();
        let (_, version2) = get_schema_mirror(&pool).await.unwrap().unwrap();
        assert_eq!(version2, 2);
        assert_eq!(quick_check(&pool).await.unwrap(), "ok");
    }

    /// 21 表在册（19 业务 + sync_outbox + schema_version）：§4.6 建库口径 + learn_ 前缀不发明的反向断言。
    #[tokio::test]
    async fn table_roster_is_complete() {
        let pool = pool().await;
        run_migrations(&pool).await.unwrap();
        let count: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name IN (\
             'course','chapter','lesson','lesson_resource','enrollment','lesson_progress', \
             'course_member','assignment','submission','exam','question','attempt','answer', \
             'deck','card','review_log','review_outbox','deck_member','card_deck_link', \
             'sync_outbox','schema_version')",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(count, 21, "19 业务表 + sync_outbox + schema_version");
        // 无 learn_ 前缀发明（表名口径 §L3.2 原名）。
        let prefixed: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name LIKE 'learn_%' \
             AND name != '_sqlx_migrations'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(prefixed, 0);
        // learn 域不建 items 视图（域稿 §L3.2 无投影实体）。
        let items_view: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'view' AND name = 'items'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(items_view, 0);
    }
}

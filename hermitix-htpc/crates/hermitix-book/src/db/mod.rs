//! hermitix-book db 模块：book.db 本地缓存层（M7-a；ADR-002 客户端数据层；03 卷 §4.4 迁移 0009）。
//! 全表定位（§4.4 定位声明 + 14:26 裁决）：book.db 全表 = 缓存镜像 / 本地优先表，服务端
//! MySQL（book-plugin）+ S3 为唯一事实来源；SQLite 只存 object_key 与本地派生键（不变式 I2）。
//! D-BOO-01 读路由 search/findById/read 无 user_id 过滤（跨用户可见可读）→ `books.user_id`
//! 列溯源 + `idx_book_user` 属主过滤已备，当前共享库呈现兜底（终裁后只改查询不改表）；
//! D-BOO-02 上传 dedup 跨用户误 409 → 客户端上传前本地预检（同 user_id 下 title+format+
//! file_size 近似，books::find_upload_duplicate）+ 409 提示「重命名或换格式重试」。
//! 阅读进度不在本库：BOO-04 服务端 ReadingProgress 投影落 meta.db §3.2（跨域进度唯一存储，
//! 本库禁建 reading_progress 第二份）；authors 无独立表（author=books 普通字符串列，分组走
//! v_books_by_author 派生视图）；参考稿 series/isbn/publisher/published_year/page_count/
//! cover_key/genres/tags/reading_progress 列零出现。
//! 本地优先不同步：bookmarks（书签/笔记）/ book_wants（想读）/ book_downloads（任务态）服务端
//! 端点 planned（T-BOO-04），ADR + 服务端扩展前不入 sync_outbox；bookmarks.position 为不透明串
//! （BOO-G03 无语义标定 → 原样存取不解析）；book_downloads.local_path 为 §9 敏感列（禁入日志，
//! 仓储层只落库不外泄，业务层日志须脱敏）。
//! sync_outbox（§5.1 逐字复用）当前无登记同步实体（书库=服务端真相镜像、进度在 meta、书签/
//! 想读服务端未提供）：表按红线预建、实体随 M5 服务端扩展 + ADR 登记（02 §5.5）。
//! 公共件口径：PRAGMA user_version 为权威，schema_version 为可读镜像行（db_name 固定 'book'）；
//! 不建第二份 sync_state（同步游标归 meta.db scope='book'，跨库不落本库）。
//! 全部仓储函数泛型 Executor：调用方可在 pool.begin() 后传 &mut tx，兑现 P1 同库同事务红线。

pub mod bookmarks;
pub mod books;
pub mod downloads;
pub mod wants;

use sqlx::sqlite::SqlitePoolOptions;
use sqlx::SqlitePool;

/// 连接 book.db（双形态：`sqlite::memory:` 内存 / 文件路径；create_if_missing 允许首次建库）。
/// 客户端约定 max_connections=4，单库无并发写压力。
pub async fn connect(url: &str) -> Result<SqlitePool, sqlx::Error> {
    let options: sqlx::sqlite::SqliteConnectOptions = url.parse()?;
    SqlitePoolOptions::new()
        .max_connections(4)
        .connect_with(options.create_if_missing(true))
        .await
}

/// 文件路径直连（RT-4 app 阅读桥）：不经 URL 解析——Windows 路径反斜杠/非 ASCII
/// 段（Profile 目录可含中文名）零转义负担；create_if_missing 允许首次建库。
/// connect() 的 URL 形态保留给测试与内存场景，两条路径同策略同池参
/// （镜像批次 C-1 media `db::connect_file`）。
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
/// 故迁移后由应用层显式置位，并回写 schema_version 可读镜像行（db_name 固定 'book'）。
pub async fn run_migrations(pool: &SqlitePool) -> Result<(), sqlx::migrate::MigrateError> {
    sqlx::migrate!("./migrations/sqlite").run(pool).await?;
    let version: i64 = sqlx::query_scalar("SELECT COALESCE(MAX(version), 0) FROM _sqlx_migrations")
        .fetch_one(pool)
        .await?;
    // PRAGMA 不接受参数绑定；version 取自本仓迁移清单最大值（整数，无注入面）。
    sqlx::query(&format!("PRAGMA user_version = {version}"))
        .execute(pool)
        .await?;
    set_schema_mirror(pool, version, "book 0001_init").await?;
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
        sqlx::query_as("SELECT db_name, version FROM schema_version WHERE db_name = 'book'")
            .fetch_optional(executor)
            .await?;
    Ok(row)
}

/// UPSERT schema_version 镜像行（db_name 固定 'book'；权威 PRAGMA user_version 不动）。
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
         VALUES('book', ?, strftime('%Y-%m-%dT%H:%M:%fZ','now'), ?) \
         ON CONFLICT(db_name) DO UPDATE SET \
         version = excluded.version, applied_at = excluded.applied_at, note = excluded.note",
    )
    .bind(version)
    .bind(note)
    .execute(executor)
    .await?;
    Ok(())
}

/// 本地 TXT_NOW 同族 ISO-8601 UTC 毫秒串（chrono 侧生成）：调用方在 DB DEFAULT 之外
/// 需显式传时间戳的场景使用（如镜像刷新带外戳、本地优先表 LWW 显式 stamp）。
/// 格式与 SQLite `strftime('%Y-%m-%dT%H:%M:%fZ','now')` 同族
/// （`%.3f`=毫秒三点；chrono `%f` 是纳秒九位，不可混用）。
pub fn now_iso() -> String {
    chrono::Utc::now()
        .format("%Y-%m-%dT%H:%M:%S%.3fZ")
        .to_string()
}

// ====== sync_outbox（§5.1 逐字复用：book 业务写 WAL，同库同事务） ======

/// sync_outbox 待推条目投影（media 范本同形；created_at DEFAULT TXT_NOW 不入投影）。
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct OutboxEntry {
    pub id: i64,
    pub entity_type: String,
    pub entity_id: String,
    pub op: String,
    pub payload: Option<String>,
    pub client_seq: i64,
    pub base_cursor: Option<i64>,
    pub attempts: i64,
}

/// 入队一条写意图（§5.2 幂等键成分：entity_type/entity_id/op/payload_version/client_seq）。
/// op 仅允许 'upsert'/'delete'（DB CHECK 兜底）；返回自增 id。
/// book 域当前无登记同步实体（书库=服务端真相镜像、进度在 meta.db、书签/想读服务端未提供）：
/// 实体由调用方传入，DB 不设实体白名单 CHECK，M5 服务端扩展 + ADR 后按 02 §5.5 登记。
pub async fn enqueue<'e, E>(
    executor: E,
    entity_type: &str,
    entity_id: &str,
    op: &str,
    payload: Option<&str>,
    client_seq: i64,
    base_cursor: Option<i64>,
) -> Result<i64, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO sync_outbox(entity_type, entity_id, op, payload, client_seq, base_cursor) \
         VALUES(?,?,?,?,?,?) RETURNING id",
    )
    .bind(entity_type)
    .bind(entity_id)
    .bind(op)
    .bind(payload)
    .bind(client_seq)
    .bind(base_cursor)
    .fetch_one(executor)
    .await?;
    Ok(id)
}

/// 取待推批次（pushed=0 按 id 升序；命中 idx_outbox_pending；limit 截断）。
pub async fn list_pending<'e, E>(executor: E, limit: i64) -> Result<Vec<OutboxEntry>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let rows: Vec<OutboxEntry> = sqlx::query_as(
        "SELECT id, entity_type, entity_id, op, payload, client_seq, base_cursor, attempts \
         FROM sync_outbox WHERE pushed = 0 ORDER BY id LIMIT ?",
    )
    .bind(limit)
    .fetch_all(executor)
    .await?;
    Ok(rows)
}

/// 标记已推（pushed=1，仅命中未推行；重复 mark 返回 0）；空 ids 直接返回 0
/// （占位符按数量生成，绝不拼值）。
pub async fn mark_pushed<'e, E>(executor: E, ids: &[i64]) -> Result<u64, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    if ids.is_empty() {
        return Ok(0);
    }
    let placeholders = vec!["?"; ids.len()].join(",");
    let sql =
        format!("UPDATE sync_outbox SET pushed = 1 WHERE pushed = 0 AND id IN ({placeholders})");
    let mut q = sqlx::query(&sql);
    for id in ids {
        q = q.bind(id);
    }
    let res = q.execute(executor).await?;
    Ok(res.rows_affected())
}

/// 登记一次失败尝试（attempts+1 + last_error；8 次入 dead-letter 由同步器判 pushed=-1）。
pub async fn mark_attempt<'e, E>(executor: E, id: i64, error: &str) -> Result<u64, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let res =
        sqlx::query("UPDATE sync_outbox SET attempts = attempts + 1, last_error = ? WHERE id = ?")
            .bind(error)
            .bind(id)
            .execute(executor)
            .await?;
    Ok(res.rows_affected())
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn pool() -> SqlitePool {
        connect("sqlite::memory:").await.unwrap()
    }

    /// now_iso 与 TXT_NOW 同族：可被 chrono 解析回 DateTime（毫秒三点 Z 后缀）。
    #[test]
    fn now_iso_is_txt_now_family() {
        let s = now_iso();
        assert_eq!(s.len(), "2026-11-29T12:00:00.000Z".len());
        assert!(s.ends_with('Z'));
        assert!(chrono::DateTime::parse_from_rfc3339(&s).is_ok());
    }

    /// 迁移幂等：二次执行为 no-op；user_version=1（全局台账 0009）；schema 镜像固定 'book'。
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
        let (db, version) = get_schema_mirror(&pool).await.unwrap().unwrap();
        assert_eq!(db, "book");
        assert_eq!(version, 1);
    }

    /// connect_file 直连文件库（RT-4 阅读桥缓存库）：政策目录临时文件 + 迁移 +
    /// 快检 ok；非 ASCII 文件名同样可建（Windows 路径不走 URL 转义）。
    #[tokio::test]
    async fn connect_file_builds_and_migrates_file_db() {
        let dir = tempfile::tempdir_in(hermitix_core::tmp::unique("book-connect-file"))
            .expect("tempdir in policy dir");
        let path = dir.path().join("缓存-书籍.db");
        let pool = connect_file(&path).await.expect("connect_file");
        run_migrations(&pool).await.expect("migrate");
        assert_eq!(quick_check(&pool).await.unwrap(), "ok");
        assert!(path.exists(), "文件库应落盘");
    }

    /// schema_version 镜像 roundtrip：迁移自动写入，set 可覆写（不动权威 user_version）。
    #[tokio::test]
    async fn schema_mirror_roundtrip() {
        let pool = pool().await;
        run_migrations(&pool).await.unwrap();
        set_schema_mirror(&pool, 2, "book 0002_later")
            .await
            .unwrap();
        let (_, version2) = get_schema_mirror(&pool).await.unwrap().unwrap();
        assert_eq!(version2, 2);
        let uv: i64 = sqlx::query_scalar("PRAGMA user_version")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(
            uv, 1,
            "PRAGMA user_version 为权威，set_schema_mirror 不动它"
        );
        assert_eq!(quick_check(&pool).await.unwrap(), "ok");
    }

    /// 8 对象在册（books/bookmarks/book_wants/book_downloads + v_books_by_author/items 两视图
    /// + sync_outbox + schema_version）：§4.4 建库口径 + 反向断言。
    #[tokio::test]
    async fn object_roster_is_complete() {
        let pool = pool().await;
        run_migrations(&pool).await.unwrap();
        let count: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM sqlite_master WHERE name IN (\
             'books','bookmarks','book_wants','book_downloads', \
             'v_books_by_author','items','sync_outbox','schema_version')",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(count, 8, "4 表 + 2 视图 + sync_outbox + schema_version");
        for view in ["v_books_by_author", "items"] {
            let view_type: String =
                sqlx::query_scalar("SELECT type FROM sqlite_master WHERE name = ?")
                    .bind(view)
                    .fetch_one(&pool)
                    .await
                    .unwrap();
            assert_eq!(view_type, "view", "{view} 必须是视图");
        }
        // 禁建 reading_progress 表（阅读进度唯一存储=meta.db §3.2，P5 单一口径）。
        let progress: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'reading_progress'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(progress, 0);
        // 禁建 authors 独立表（author=books 普通字符串列；分组走派生视图）。
        let authors: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'authors'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(authors, 0);
        // 不建第二份 sync_state（同步游标归 meta.db scope='book'）。
        let sync_state: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'sync_state'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(sync_state, 0);
        // schema_version 单镜像行（db_name 固定 'book'，无第二库名行）。
        let sv: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM schema_version")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(sv, 1);
    }

    /// sync_outbox 状态机：enqueue→list_pending 升序→mark_pushed 批量 + mark_attempt + 非法 op 拒收。
    /// book 域当前无登记同步实体（书库/进度/书签/想读均不同步），本条只钉预建表的契约形态。
    #[tokio::test]
    async fn outbox_lifecycle() {
        let pool = pool().await;
        run_migrations(&pool).await.unwrap();
        let i1 = enqueue(
            &pool,
            "book",
            "b1",
            "upsert",
            Some("{\"title\":\"夜行\"}"),
            1,
            Some(0),
        )
        .await
        .unwrap();
        let i2 = enqueue(&pool, "book", "b2", "delete", None, 2, None)
            .await
            .unwrap();
        assert!(i1 < i2);
        let pending = list_pending(&pool, 10).await.unwrap();
        assert_eq!(
            pending.iter().map(|p| p.id).collect::<Vec<_>>(),
            vec![i1, i2]
        );
        assert_eq!(pending[1].op, "delete");
        assert_eq!(pending[1].payload, None);
        assert_eq!(pending[0].base_cursor, Some(0));
        assert_eq!(list_pending(&pool, 1).await.unwrap().len(), 1);
        assert_eq!(mark_pushed(&pool, &[i1]).await.unwrap(), 1);
        assert_eq!(mark_pushed(&pool, &[i1]).await.unwrap(), 0);
        assert_eq!(mark_pushed(&pool, &[]).await.unwrap(), 0);
        assert_eq!(list_pending(&pool, 10).await.unwrap().len(), 1);
        assert_eq!(mark_attempt(&pool, i2, "timeout").await.unwrap(), 1);
        assert_eq!(list_pending(&pool, 10).await.unwrap()[0].attempts, 1);
        // 非法 op（如 'merge'）触发 DB CHECK 报错，且不损伤库。
        assert!(enqueue(&pool, "book", "b9", "merge", None, 9, None)
            .await
            .is_err());
        assert_eq!(quick_check(&pool).await.unwrap(), "ok");
    }
}

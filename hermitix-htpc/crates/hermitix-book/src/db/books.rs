//! books 镜像仓储（03 卷 §4.4，迁移 0009）：Book 8 字段实测镜像 + BOO-25 offline 标记 +
//! cover_thumb_id 本地派生列。定位=缓存镜像（服务端 MySQL+S3=唯一真相）：object_key 走 S3
//! （read=presign JSON 直链，非章节内容端点；PDF 直开 / EPUB epubjs 客户端自理）。
//! D-BOO-01：读路径 search/findById/read 无 userId 隔离（跨用户可见可读）→ user_id 列溯源、
//! idx_book_user 属主过滤已备（list_by_user），当前共享库呈现兜底（终裁后只改查询不改表）；
//! D-BOO-02：上传 dedup 跨用户误 409 → find_upload_duplicate 本地预检（同 user_id 下
//! title+format+file_size 近似，走 (user_id) 索引）+ 409 提示「重命名或换格式重试」。
//! 参考稿列零出现：series/isbn/publisher/published_year/page_count/cover_key/genres/tags/
//! reading_progress 均不建列（04 §4.4 字段级实证）；author=单值字符串列（服务端无 authors 实体，
//! 分组走 v_books_by_author 派生视图）；format 仅 pdf/epub 两值（DB CHECK 闭集，无 cbz）；
//! 书无重复实体 → 不建 (title,format) 型第二唯一约束，幂等锚=ON CONFLICT(id)。
//! upsert LWW：created_at=COALESCE(excluded.created_at, books.created_at) 镜像兜底、
//! updated_at=MAX(excluded.updated_at, books.updated_at) 单调不减（VALUES 侧 COALESCE(?, TXT_NOW)），
//! fetched_at=本地拉取时刻 TXT_NOW；整批单语句多行 INSERT（常量拼头+逐行占位，绝不拼值）。
//! 全部函数泛型 Executor：调用方可传 &pool 或 &mut tx，兑现 P1 同库同事务红线。

/// books 镜像行（fetched_at 由 DB TXT_NOW 自管，不入投影；created_at/updated_at 显式入投影
/// 以支撑 LWW 比较与镜像回读）。
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct BookRow {
    pub id: String,
    /// 服务端归属（D-BOO-01 全库可见，本列溯源；共享库呈现不加过滤）。
    pub user_id: String,
    pub title: String,
    /// 单值字符串列（非数组；服务端无 authors 实体，分组走 v_books_by_author）。
    pub author: Option<String>,
    /// 仅 pdf/epub 两值（DB CHECK 闭集；上传契约同域）。
    pub format: String,
    /// S3 键（read=presign JSON 直链，非 206 二进制流；PDF 直开/EPUB epubjs 客户端自理）。
    pub object_key: String,
    pub file_size: i64,
    /// BOO-25 已下载标记（1=cache/downloads 有本体；镜像刷新不清除）。
    pub offline: bool,
    /// 封面本地派生（pdf/epub 格式图标或首面缩略图键；items 视图 cover_thumb_id 源）。
    pub cover_thumb_id: Option<String>,
    /// 服务端 createdAt 镜像（缺省时 COALESCE 兜底 TXT_NOW，冲突时保留旧镜像值）。
    pub created_at: Option<String>,
    /// LWW 显式 stamp（None → DB TXT_NOW；冲突时 MAX 防回退）。
    pub updated_at: Option<String>,
    /// 本地 tombstone（服务端软删投影）。
    pub deleted: bool,
    pub deleted_at: Option<String>,
}

const UPSERT_HEAD: &str = "INSERT INTO books( \
     id, user_id, title, author, format, object_key, file_size, offline, cover_thumb_id, \
     created_at, updated_at, deleted, deleted_at) VALUES";

/// 单行 13 个列占位（created_at/updated_at 走 COALESCE(?, TXT_NOW)：镜像缺省不落 NULL、
/// LWW stamp 缺省落本地刷新时刻）；按行数重复生成，绝不拼值。
const UPSERT_ROW: &str = "(?,?,?,?,?,?,?,?,?, \
     COALESCE(?, strftime('%Y-%m-%dT%H:%M:%fZ','now')), \
     COALESCE(?, strftime('%Y-%m-%dT%H:%M:%fZ','now')),?,?)";

const UPSERT_TAIL: &str = " \
     ON CONFLICT(id) DO UPDATE SET \
     user_id = excluded.user_id, title = excluded.title, author = excluded.author, \
     format = excluded.format, object_key = excluded.object_key, \
     file_size = excluded.file_size, offline = excluded.offline, \
     cover_thumb_id = excluded.cover_thumb_id, \
     created_at = COALESCE(books.created_at, excluded.created_at), \
     deleted = excluded.deleted, deleted_at = excluded.deleted_at, \
     fetched_at = strftime('%Y-%m-%dT%H:%M:%fZ','now'), \
     updated_at = MAX(excluded.updated_at, books.updated_at)";

/// 书籍列投影（fetched_at 之外的读写同构；list/search/by_* 共用）。
const SELECT_COLS: &str = "SELECT id, user_id, title, author, format, object_key, file_size, \
     offline, cover_thumb_id, created_at, updated_at, deleted, deleted_at FROM books";

/// 分页默认 limit（服务端口径同默认 50；03 §4.4 演进注意①）。
pub const DEFAULT_LIMIT: i64 = 50;

/// limit clamp：非正值回退默认 50，其余收敛 1..=500（客户端先行收敛省必败往返）。
pub fn clamp_limit(limit: i64) -> i64 {
    if limit <= 0 {
        DEFAULT_LIMIT
    } else {
        limit.clamp(1, 500)
    }
}

/// offset clamp：负值归 0（服务端无负偏移语义）。
pub fn clamp_offset(offset: i64) -> i64 {
    offset.max(0)
}

/// 整批镜像 upsert（服务端刷新语义，created_at 镜像随行 COALESCE 兜底，二次执行幂等）。
/// 单语句多行 INSERT：整批一次 execute（原子；executor 只消费一次，
/// &SqlitePool 与 &mut tx 均可传入，兑现 P1 同库同事务红线）。返回影响行数。
pub async fn upsert_books<'e, E>(executor: E, rows: &[BookRow]) -> Result<u64, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    if rows.is_empty() {
        return Ok(0);
    }
    let mut sql = String::from(UPSERT_HEAD);
    sql.push(' ');
    sql.push_str(UPSERT_ROW);
    for _ in 1..rows.len() {
        sql.push(',');
        sql.push_str(UPSERT_ROW);
    }
    sql.push_str(UPSERT_TAIL);
    let mut q = sqlx::query(&sql);
    for r in rows {
        q = q
            .bind(&r.id)
            .bind(&r.user_id)
            .bind(&r.title)
            .bind(r.author.as_deref())
            .bind(&r.format)
            .bind(&r.object_key)
            .bind(r.file_size)
            .bind(r.offline)
            .bind(r.cover_thumb_id.as_deref())
            .bind(r.created_at.as_deref())
            .bind(r.updated_at.as_deref())
            .bind(r.deleted)
            .bind(r.deleted_at.as_deref());
    }
    let res = q.execute(executor).await?;
    Ok(res.rows_affected())
}

/// 全列回读（单 id：「读原行→改字段→upsert 回写」流程的取行口；不存在返 None）。
pub async fn get_book<'e, E>(executor: E, id: &str) -> Result<Option<BookRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let row: Option<BookRow> = sqlx::query_as(&format!("{SELECT_COLS} WHERE id = ?"))
        .bind(id)
        .fetch_optional(executor)
        .await?;
    Ok(row)
}

/// 书架分页（排 deleted；updated_at 倒序 + id tiebreak；limit clamp 1..500 默认 50 + offset）。
/// 深翻页 keyset(updated_at,id) 口径（响应无 total，03 §4.4 演进注意①）。
pub async fn list_books<'e, E>(
    executor: E,
    limit: i64,
    offset: i64,
) -> Result<Vec<BookRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let rows: Vec<BookRow> = sqlx::query_as(&format!(
        "{SELECT_COLS} WHERE deleted = 0 ORDER BY updated_at DESC, id LIMIT ? OFFSET ?"
    ))
    .bind(clamp_limit(limit))
    .bind(clamp_offset(offset))
    .fetch_all(executor)
    .await?;
    Ok(rows)
}

/// q 检索（命中 idx_book_title：title LIKE '%q%'、排 deleted、按 title；clamp 同上）。
pub async fn search_books<'e, E>(
    executor: E,
    q: &str,
    limit: i64,
    offset: i64,
) -> Result<Vec<BookRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let rows: Vec<BookRow> = sqlx::query_as(&format!(
        "{SELECT_COLS} WHERE deleted = 0 AND title LIKE '%' || ? || '%' \
         ORDER BY title LIMIT ? OFFSET ?"
    ))
    .bind(q)
    .bind(clamp_limit(limit))
    .bind(clamp_offset(offset))
    .fetch_all(executor)
    .await?;
    Ok(rows)
}

/// 按作者浏览兜底（命中 idx_book_author；author 精确匹配、排 deleted、按 title）。
pub async fn list_by_author<'e, E>(executor: E, author: &str) -> Result<Vec<BookRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let rows: Vec<BookRow> = sqlx::query_as(&format!(
        "{SELECT_COLS} WHERE author = ? AND deleted = 0 ORDER BY title"
    ))
    .bind(author)
    .fetch_all(executor)
    .await?;
    Ok(rows)
}

/// 属主过滤读口（命中 idx_book_user；D-BOO-01 私有化终裁后只改查询不改表，
/// 当前共享库呈现兜底=list_books 不加过滤，本函数为已备属主面）。
pub async fn list_by_user<'e, E>(executor: E, user_id: &str) -> Result<Vec<BookRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let rows: Vec<BookRow> = sqlx::query_as(&format!(
        "{SELECT_COLS} WHERE user_id = ? AND deleted = 0 ORDER BY updated_at DESC, id"
    ))
    .bind(user_id)
    .fetch_all(executor)
    .await?;
    Ok(rows)
}

/// D-BOO-02 上传前本地预检：同 user_id 下 title+format+file_size 近似命中返首行
/// （排队列走 (user_id) 索引；命中即提示「重命名或换格式重试」，禁跨用户比较——
/// 服务端 dedup 本就跨用户误判，客户端只做同属主近似）。
pub async fn find_upload_duplicate<'e, E>(
    executor: E,
    user_id: &str,
    title: &str,
    format: &str,
    file_size: i64,
) -> Result<Option<BookRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let row: Option<BookRow> = sqlx::query_as(&format!(
        "{SELECT_COLS} WHERE user_id = ? AND title = ? AND format = ? AND file_size = ? \
         AND deleted = 0 LIMIT 1"
    ))
    .bind(user_id)
    .bind(title)
    .bind(format)
    .bind(file_size)
    .fetch_optional(executor)
    .await?;
    Ok(row)
}

/// BOO-25 离线标记（1=cache/downloads 有本体；镜像刷新不清除，只由下载任务态翻转）。
/// 仅命中未删行；幂等（重复置位返 0）。
pub async fn set_offline<'e, E>(executor: E, id: &str, offline: bool) -> Result<u64, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let res = sqlx::query(
        "UPDATE books SET offline = ?, \
         updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now') \
         WHERE id = ? AND deleted = 0 AND offline != ?",
    )
    .bind(offline)
    .bind(id)
    .bind(offline)
    .execute(executor)
    .await?;
    Ok(res.rows_affected())
}

/// 本地 tombstone（deleted=1 + deleted_at=now + updated_at 刷新；仅命中存活行，重复删返 0；幂等）。
pub async fn soft_delete<'e, E>(executor: E, id: &str) -> Result<u64, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let res = sqlx::query(
        "UPDATE books SET deleted = 1, \
         deleted_at = strftime('%Y-%m-%dT%H:%M:%fZ','now'), \
         updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id = ? AND deleted = 0",
    )
    .bind(id)
    .execute(executor)
    .await?;
    Ok(res.rows_affected())
}

/// v_books_by_author 派生分组行（本地派生视图：排 deleted、author 非空；禁入 outbox）。
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct AuthorGroup {
    pub author: String,
    pub book_count: i64,
    /// 组内最早 created_at（MIN 聚合）。
    pub first_added: Option<String>,
}

/// 按作者分组读口（本地派生；book_count 倒序 + author 保序）。
pub async fn list_author_groups<'e, E>(executor: E) -> Result<Vec<AuthorGroup>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let rows: Vec<AuthorGroup> = sqlx::query_as(
        "SELECT author, book_count, first_added FROM v_books_by_author \
         ORDER BY book_count DESC, author",
    )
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

    fn book(id: &str, title: &str, author: Option<&str>, format: &str) -> BookRow {
        BookRow {
            id: id.into(),
            user_id: "u1".into(),
            title: title.into(),
            author: author.map(str::to_string),
            format: format.into(),
            object_key: format!("books/{id}.{format}"),
            file_size: 4096,
            offline: false,
            cover_thumb_id: None,
            created_at: Some("2026-10-01T00:00:00.000Z".into()),
            updated_at: None,
            deleted: false,
            deleted_at: None,
        }
    }

    /// 镜像 upsert roundtrip：全列回读一致 + 二次幂等 + 空批 0 + clamp 边界 +
    /// LWW：created_at 镜像 COALESCE 兜底、updated_at MAX 防回退（未来 stamp 不被本地 now 覆盖）。
    #[tokio::test]
    async fn book_upsert_roundtrip_and_lww() {
        let pool = pool().await;
        let rows = vec![
            book("b1", "夜行", Some("夜鹿"), "pdf"),
            book("b2", "黎明", None, "epub"),
        ];
        assert_eq!(upsert_books(&pool, &rows).await.unwrap(), 2);
        assert_eq!(upsert_books(&pool, &rows).await.unwrap(), 2, "二次幂等");
        assert_eq!(upsert_books(&pool, &[]).await.unwrap(), 0);
        let read = get_book(&pool, "b1").await.unwrap().expect("应读到");
        // updated_at 由 DB TXT_NOW 自管（写入行 None、回读 Some），归一后逐列等值。
        let expected = BookRow {
            updated_at: read.updated_at.clone(),
            ..rows[0].clone()
        };
        assert_eq!(read, expected, "除 DB 自管 updated_at 外全列一致");
        assert!(get_book(&pool, "nope").await.unwrap().is_none());
        // created_at 兜底：写入 NULL 镜像时保留旧值（不落 NULL）。
        let mut patch = rows[0].clone();
        patch.created_at = None;
        upsert_books(&pool, &[patch]).await.unwrap();
        assert_eq!(
            get_book(&pool, "b1")
                .await
                .unwrap()
                .unwrap()
                .created_at
                .as_deref(),
            Some("2026-10-01T00:00:00.000Z")
        );
        // LWW：未来 stamp 落库后，无 stamp 刷新不得回退（MAX 单调不减）。
        let future = BookRow {
            updated_at: Some("2030-01-01T00:00:00.000Z".into()),
            ..book("b3", "远客", Some("周迅"), "epub")
        };
        upsert_books(&pool, &[future]).await.unwrap();
        assert_eq!(
            get_book(&pool, "b3")
                .await
                .unwrap()
                .unwrap()
                .updated_at
                .as_deref(),
            Some("2030-01-01T00:00:00.000Z")
        );
        upsert_books(&pool, &[book("b3", "远客", Some("周迅"), "epub")])
            .await
            .unwrap();
        assert_eq!(
            get_book(&pool, "b3")
                .await
                .unwrap()
                .unwrap()
                .updated_at
                .as_deref(),
            Some("2030-01-01T00:00:00.000Z"),
            "MAX(excluded, books) 防回退"
        );
        assert_eq!(clamp_limit(0), 50);
        assert_eq!(clamp_limit(501), 500);
        assert_eq!(clamp_offset(-3), 0);
    }

    /// list 分页 + search + by_author + by_user（属主已备）+ 上传预检 + offline + soft_delete。
    #[tokio::test]
    async fn book_lists_search_and_soft_delete() {
        let pool = pool().await;
        let mut other = book("b9", "夜航", Some("别人"), "pdf");
        other.user_id = "u2".into();
        upsert_books(
            &pool,
            &[
                book("b1", "夜行", Some("夜鹿"), "pdf"),
                book("b2", "夜灯", Some("夜鹿"), "epub"),
                book("b3", "白页", None, "pdf"),
                other,
            ],
        )
        .await
        .unwrap();
        // list：clamp + 翻页。
        assert_eq!(list_books(&pool, 2, 0).await.unwrap().len(), 2);
        assert_eq!(list_books(&pool, 2, 3).await.unwrap().len(), 1);
        // search：title LIKE '夜' 命中 b1/b2（不含 u2 的 b9？共享库呈现=全库可见→命中 3）。
        assert_eq!(search_books(&pool, "夜", 10, 0).await.unwrap().len(), 3);
        // by_author：精确匹配 + 按 title。
        let by_author = list_by_author(&pool, "夜鹿").await.unwrap();
        assert_eq!(
            by_author.iter().map(|b| b.id.as_str()).collect::<Vec<_>>(),
            vec!["b2", "b1"],
            "ORDER BY title（夜灯<夜行）"
        );
        assert!(list_by_author(&pool, "不存在").await.unwrap().is_empty());
        assert!(list_by_author(&pool, "周迅").await.unwrap().is_empty());
        // by_user：属主过滤（D-BOO-01 私有化已备查询，当前共享库 list 不加过滤）。
        assert_eq!(list_by_user(&pool, "u1").await.unwrap().len(), 3);
        assert_eq!(list_by_user(&pool, "u2").await.unwrap().len(), 1);
        // D-BOO-02 本地预检：同 user_id+title+format+file_size 命中；换 user_id 不命中（不跨用户误判）。
        let dup = find_upload_duplicate(&pool, "u1", "夜行", "pdf", 4096)
            .await
            .unwrap();
        assert_eq!(dup.map(|b| b.id), Some("b1".to_string()));
        assert!(
            find_upload_duplicate(&pool, "u2", "夜行", "pdf", 4096)
                .await
                .unwrap()
                .is_none(),
            "禁跨用户比较（服务端 dedup 跨用户误 409 的客户端纠偏）"
        );
        assert!(
            find_upload_duplicate(&pool, "u1", "夜行", "epub", 4096)
                .await
                .unwrap()
                .is_none(),
            "format 不同不算近似"
        );
        // offline 标记：置位 → 回读 → 幂等重复置位返 0。
        assert_eq!(set_offline(&pool, "b1", true).await.unwrap(), 1);
        assert!(get_book(&pool, "b1").await.unwrap().unwrap().offline);
        assert_eq!(set_offline(&pool, "b1", true).await.unwrap(), 0);
        // soft_delete：列表/search/by_author 排除，get 仍可见（tombstone）。
        assert_eq!(soft_delete(&pool, "b1").await.unwrap(), 1);
        assert_eq!(soft_delete(&pool, "b1").await.unwrap(), 0);
        assert_eq!(soft_delete(&pool, "ghost").await.unwrap(), 0);
        assert_eq!(list_books(&pool, 10, 0).await.unwrap().len(), 3);
        assert_eq!(search_books(&pool, "夜", 10, 0).await.unwrap().len(), 2);
        assert_eq!(list_by_author(&pool, "夜鹿").await.unwrap().len(), 1);
        assert!(get_book(&pool, "b1").await.unwrap().unwrap().deleted);
        assert_eq!(crate::db::quick_check(&pool).await.unwrap(), "ok");
    }

    /// v_books_by_author 派生分组：按 author GROUP BY、排 deleted 与 author 空值、
    /// book_count 聚合 + first_added=MIN(created_at)；两视图均本地派生、禁入 outbox。
    #[tokio::test]
    async fn author_groups_are_derived_view() {
        let pool = pool().await;
        let mut older = book("b1", "春序", Some("夜鹿"), "pdf");
        older.created_at = Some("2026-01-01T00:00:00.000Z".into());
        let mut newer = book("b2", "夏记", Some("夜鹿"), "epub");
        newer.created_at = Some("2026-06-01T00:00:00.000Z".into());
        upsert_books(
            &pool,
            &[older, newer, book("b3", "断章", Some("周迅"), "pdf")],
        )
        .await
        .unwrap();
        // 无 author 行不入分组；deleted 行不入分组。
        upsert_books(&pool, &[book("b4", "无名", None, "pdf")])
            .await
            .unwrap();
        soft_delete(&pool, "b3").await.unwrap();
        let groups = list_author_groups(&pool).await.unwrap();
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].author, "夜鹿");
        assert_eq!(groups[0].book_count, 2);
        assert_eq!(
            groups[0].first_added.as_deref(),
            Some("2026-01-01T00:00:00.000Z"),
            "MIN(created_at)"
        );
        assert_eq!(crate::db::quick_check(&pool).await.unwrap(), "ok");
    }
}

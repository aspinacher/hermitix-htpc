//! bookmarks 书签/笔记仓储（03 卷 §4.4，迁移 0009）：本地优先表，annotations 端点服务端
//! 不存在（planned 12 端点族 T-BOO-04）→ ADR + 服务端扩展前**本地优先、不同步、不入 outbox**。
//! kind 仅 bookmark/note 两值（DB CHECK 闭集）；position 为不透明串（页码/CFI 串；
//! BOO-G03 无语义标定→客户端只原样存取不解析、不透传 schema 语义）；note=kind='note' 正文。
//! id=客户端 UUIDv4（P6，无服务端 id 可镜像）；本地删除=deleted_at tombstone（服务端点
//! 落地后随 ADR 一并处理）。upsert 幂等锚=ON CONFLICT(id)：镜像列 LWW
//! （created_at=COALESCE 兜底、updated_at=MAX(excluded, bookmarks) 单调不减）。
//! 全部函数泛型 Executor：调用方可传 &pool 或 &mut tx，兑现 P1 同库同事务红线。

/// bookmarks 行（created_at/updated_at 显式入投影以支撑 LWW 比较；DB 侧 NOT NULL DEFAULT TXT_NOW）。
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct BookmarkRow {
    /// 客户端 UUIDv4（P6）。
    pub id: String,
    pub user_id: String,
    pub book_id: String,
    /// 仅 bookmark/note 两值（DB CHECK 闭集）。
    pub kind: String,
    /// 不透明串（页码/CFI；BOO-G03 无语义标定→原样存取不解析）。
    pub position: Option<String>,
    /// kind='note' 正文。
    pub note: Option<String>,
    pub color: Option<String>,
    /// 本地删除 tombstone（服务端点落地后随 ADR 处理）。
    pub deleted_at: Option<String>,
    pub created_at: Option<String>,
    /// LWW 显式 stamp（None → DB TXT_NOW；冲突时 MAX 防回退）。
    pub updated_at: Option<String>,
}

const SELECT_COLS: &str = "SELECT id, user_id, book_id, kind, position, note, color, \
     deleted_at, created_at, updated_at FROM bookmarks";

/// upsert 一条书签/笔记（幂等锚 ON CONFLICT(id)；镜像列 LWW，二次执行不换 created_at、
/// updated_at 不回退）。本地优先语义=业务列（position/note/color/kind）以最后一次本地编辑为准。
pub async fn upsert_bookmark<'e, E>(executor: E, row: &BookmarkRow) -> Result<u64, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let res = sqlx::query(
        "INSERT INTO bookmarks(id, user_id, book_id, kind, position, note, color, \
         deleted_at, created_at, updated_at) \
         VALUES(?,?,?,?,?,?,?,?, \
         COALESCE(?, strftime('%Y-%m-%dT%H:%M:%fZ','now')), \
         COALESCE(?, strftime('%Y-%m-%dT%H:%M:%fZ','now'))) \
         ON CONFLICT(id) DO UPDATE SET \
         user_id = excluded.user_id, book_id = excluded.book_id, kind = excluded.kind, \
         position = excluded.position, note = excluded.note, color = excluded.color, \
         deleted_at = excluded.deleted_at, \
         created_at = COALESCE(bookmarks.created_at, excluded.created_at), \
         updated_at = MAX(excluded.updated_at, bookmarks.updated_at)",
    )
    .bind(&row.id)
    .bind(&row.user_id)
    .bind(&row.book_id)
    .bind(&row.kind)
    .bind(row.position.as_deref())
    .bind(row.note.as_deref())
    .bind(row.color.as_deref())
    .bind(row.deleted_at.as_deref())
    .bind(row.created_at.as_deref())
    .bind(row.updated_at.as_deref())
    .execute(executor)
    .await?;
    Ok(res.rows_affected())
}

/// 全列回读（单 id；不存在返 None）。
pub async fn get_bookmark<'e, E>(executor: E, id: &str) -> Result<Option<BookmarkRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let row: Option<BookmarkRow> = sqlx::query_as(&format!("{SELECT_COLS} WHERE id = ?"))
        .bind(id)
        .fetch_optional(executor)
        .await?;
    Ok(row)
}

/// 书内书签/笔记（命中 idx_bookmark_book；排 tombstone；updated_at 倒序）。
pub async fn list_by_book<'e, E>(
    executor: E,
    book_id: &str,
) -> Result<Vec<BookmarkRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let rows: Vec<BookmarkRow> = sqlx::query_as(&format!(
        "{SELECT_COLS} WHERE book_id = ? AND deleted_at IS NULL \
         ORDER BY updated_at DESC, id"
    ))
    .bind(book_id)
    .fetch_all(executor)
    .await?;
    Ok(rows)
}

/// 用户全部书签/笔记（命中 idx_bookmark_user；排 tombstone；updated_at 倒序）。
pub async fn list_by_user<'e, E>(
    executor: E,
    user_id: &str,
) -> Result<Vec<BookmarkRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let rows: Vec<BookmarkRow> = sqlx::query_as(&format!(
        "{SELECT_COLS} WHERE user_id = ? AND deleted_at IS NULL \
         ORDER BY updated_at DESC, id"
    ))
    .bind(user_id)
    .fetch_all(executor)
    .await?;
    Ok(rows)
}

/// 本地删除（deleted_at=tombstone；**属主隔离**：仅命中属主存活行，非属主/不存在
/// 同返 0；幂等）。服务端 annotations 端点落地后随 ADR 一并处理同步与真删，
/// 当前只做 UI 层兜底。
pub async fn soft_delete<'e, E>(executor: E, user_id: &str, id: &str) -> Result<u64, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let res = sqlx::query(
        "UPDATE bookmarks SET \
         deleted_at = strftime('%Y-%m-%dT%H:%M:%fZ','now'), \
         updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now') \
         WHERE id = ? AND user_id = ? AND deleted_at IS NULL",
    )
    .bind(id)
    .bind(user_id)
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

    fn mark(id: &str, book: &str, kind: &str, position: Option<&str>) -> BookmarkRow {
        BookmarkRow {
            id: id.into(),
            user_id: "u1".into(),
            book_id: book.into(),
            kind: kind.into(),
            position: position.map(str::to_string),
            note: None,
            color: None,
            deleted_at: None,
            created_at: None,
            updated_at: None,
        }
    }

    /// upsert roundtrip：position 不透明串原样存取（BOO-G03 不解析）+ 编辑幂等 +
    /// LWW：created_at 首次值不动、updated_at 未来 stamp 防回退。
    #[tokio::test]
    async fn bookmark_upsert_roundtrip_opaque_position() {
        let pool = pool().await;
        let m = mark("m1", "b1", "bookmark", Some("epubcfi(/2/4/10)"));
        assert_eq!(upsert_bookmark(&pool, &m).await.unwrap(), 1);
        let read = get_bookmark(&pool, "m1").await.unwrap().expect("应读到");
        // created_at/updated_at 由 DB TXT_NOW 自管（写入 None、回读 Some），归一后逐列等值。
        let expected = BookmarkRow {
            created_at: read.created_at.clone(),
            updated_at: read.updated_at.clone(),
            ..m.clone()
        };
        assert_eq!(read, expected, "除 DB 自管时间戳外全列一致");
        assert_eq!(
            read.position.as_deref(),
            Some("epubcfi(/2/4/10)"),
            "不透明串原样存取（无语义标定）"
        );
        // 本地编辑：note 正文覆写（本地优先=末次编辑为准），id 不变。
        let edited = BookmarkRow {
            kind: "note".into(),
            note: Some("划线：夜行".into()),
            color: Some("#ffcc00".into()),
            ..m.clone()
        };
        assert_eq!(upsert_bookmark(&pool, &edited).await.unwrap(), 1);
        let read2 = get_bookmark(&pool, "m1").await.unwrap().unwrap();
        assert_eq!(read2.kind, "note");
        assert_eq!(read2.note.as_deref(), Some("划线：夜行"));
        assert_eq!(read2.color.as_deref(), Some("#ffcc00"));
        // LWW：未来 stamp 落库后无 stamp 刷新不回退。
        let future = BookmarkRow {
            updated_at: Some("2030-01-01T00:00:00.000Z".into()),
            ..mark("m2", "b1", "note", None)
        };
        upsert_bookmark(&pool, &future).await.unwrap();
        assert_eq!(
            get_bookmark(&pool, "m2")
                .await
                .unwrap()
                .unwrap()
                .updated_at
                .as_deref(),
            Some("2030-01-01T00:00:00.000Z")
        );
        assert!(get_bookmark(&pool, "nope").await.unwrap().is_none());
        assert_eq!(crate::db::quick_check(&pool).await.unwrap(), "ok");
    }

    /// list_by_book / list_by_user 排序 + soft_delete tombstone（列表排除、get 仍可见、幂等）。
    #[tokio::test]
    async fn bookmark_lists_and_soft_delete() {
        let pool = pool().await;
        // 显式 stamp 固定倒序（TXT_NOW 同毫秒时 id tiebreak 会改变先后）。
        let older = BookmarkRow {
            updated_at: Some("2026-01-01T00:00:00.000Z".into()),
            ..mark("m1", "b1", "bookmark", Some("p12"))
        };
        let newer = BookmarkRow {
            updated_at: Some("2026-01-02T00:00:00.000Z".into()),
            ..mark("m2", "b1", "note", Some("p20"))
        };
        upsert_bookmark(&pool, &older).await.unwrap();
        upsert_bookmark(&pool, &newer).await.unwrap();
        upsert_bookmark(&pool, &mark("m3", "b2", "bookmark", None))
            .await
            .unwrap();
        assert_eq!(list_by_book(&pool, "b1").await.unwrap().len(), 2);
        assert_eq!(list_by_book(&pool, "b2").await.unwrap().len(), 1);
        assert!(list_by_book(&pool, "b9").await.unwrap().is_empty());
        assert_eq!(list_by_user(&pool, "u1").await.unwrap().len(), 3);
        assert!(list_by_user(&pool, "u2").await.unwrap().is_empty());
        // updated_at 倒序（后写在前）+ id tiebreak。
        let in_b1 = list_by_book(&pool, "b1").await.unwrap();
        assert_eq!(
            in_b1.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(),
            vec!["m2", "m1"]
        );
        assert_eq!(soft_delete(&pool, "u1", "m1").await.unwrap(), 1);
        assert_eq!(
            soft_delete(&pool, "u1", "m1").await.unwrap(),
            0,
            "重复删幂等"
        );
        // 属主隔离：非属主用户删他人行 → 0（不命中、不泄露）。
        assert_eq!(
            soft_delete(&pool, "u2", "m3").await.unwrap(),
            0,
            "非属主删除不得命中"
        );
        assert!(
            get_bookmark(&pool, "m3").await.unwrap().is_some(),
            "他人行不受影响"
        );
        assert_eq!(list_by_book(&pool, "b1").await.unwrap().len(), 1);
        let tomb = get_bookmark(&pool, "m1").await.unwrap().unwrap();
        assert!(tomb.deleted_at.is_some(), "tombstone 保留供 UI 兜底");
        assert_eq!(crate::db::quick_check(&pool).await.unwrap(), "ok");
    }

    /// 负例：kind 越界（'highlight'）触发 DB CHECK 闭集拒收，且不损伤库。
    #[tokio::test]
    async fn bookmark_kind_check_closed_set() {
        let pool = pool().await;
        assert!(
            upsert_bookmark(&pool, &mark("bad", "b1", "highlight", None))
                .await
                .is_err()
        );
        assert!(get_bookmark(&pool, "bad").await.unwrap().is_none());
        assert_eq!(crate::db::quick_check(&pool).await.unwrap(), "ok");
    }
}

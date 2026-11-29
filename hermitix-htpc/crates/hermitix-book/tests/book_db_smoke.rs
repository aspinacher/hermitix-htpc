//! book.db 绿地集成红线冒烟（M7-a；03 卷 §4.4 迁移 0009）：迁移幂等 → 8 对象在册 →
//! 镜像全链（books upsert→LWW→list/search/by_author/by_user→上传预检→offline→soft_delete）→
//! 派生视图（v_books_by_author 三列 / items 六列）→ 书签 opaque position → 想读幂等 →
//! 下载状态机 → sync_outbox 生命周期 → DDL 内省（列序/索引/CHECK 闭集）→ 完整性快检。
//! 口径：全表=缓存镜像/本地优先（服务端 MySQL+S3=唯一真相）；阅读进度不在本库（meta.db §3.2）、
//! authors 无独立表；bookmarks/book_wants/book_downloads 本地优先不同步不入 outbox；
//! book_downloads.local_path 为 §9 敏感列（禁入日志）。

use hermitix_book::db::{
    bookmarks::{
        get_bookmark, list_by_book as list_bookmarks_by_book, soft_delete as bookmark_soft_delete,
        upsert_bookmark, BookmarkRow,
    },
    books::{
        find_upload_duplicate, get_book, list_author_groups, list_books, list_by_author,
        list_by_user, search_books, set_offline, soft_delete as book_soft_delete, upsert_books,
        BookRow,
    },
    connect,
    downloads::{
        complete_download, get_download, list_by_stage, set_error, set_stage, update_progress,
        upsert_download, DownloadRow,
    },
    enqueue as outbox_enqueue, get_schema_mirror, list_pending as outbox_list_pending,
    mark_attempt as outbox_mark_attempt, mark_pushed as outbox_mark_pushed, quick_check,
    run_migrations, set_schema_mirror,
    wants::{add_want, is_want, list_by_user as list_wants, remove_want},
};

async fn pool() -> sqlx::SqlitePool {
    let pool = connect("sqlite::memory:").await.unwrap();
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

fn task(id: &str, book_id: &str) -> DownloadRow {
    DownloadRow {
        id: id.into(),
        user_id: "u1".into(),
        book_id: book_id.into(),
        stage: "queued".into(),
        bytes_done: 0,
        file_size: None,
        local_path: None,
        error: None,
        retry: 0,
        created_at: None,
        updated_at: None,
    }
}

#[tokio::test]
async fn book_db_greenfield_smoke() {
    let pool = pool().await;

    // 幂等 + PRAGMA user_version 置位（权威=1，全局台账 0009）+ schema 镜像固定 'book'。
    run_migrations(&pool).await.unwrap();
    let uv: i64 = sqlx::query_scalar("PRAGMA user_version")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(uv, 1);
    let (db, version) = get_schema_mirror(&pool).await.unwrap().unwrap();
    assert_eq!(db, "book");
    assert_eq!(version, 1);

    // ====== 镜像全链：books upsert→LWW→list/search/by_author/by_user ======
    let mut foreign = book("bx", "夜航", Some("别人"), "pdf");
    foreign.user_id = "u2".into();
    let rows = vec![
        book("b1", "夜行", Some("夜鹿"), "pdf"),
        book("b2", "夜灯", Some("夜鹿"), "epub"),
        book("b3", "白页", None, "pdf"),
        foreign,
    ];
    assert_eq!(upsert_books(&pool, &rows).await.unwrap(), 4);
    assert_eq!(upsert_books(&pool, &rows).await.unwrap(), 4, "二次幂等");
    assert_eq!(upsert_books(&pool, &[]).await.unwrap(), 0);
    let read = get_book(&pool, "b1").await.unwrap().expect("应读到");
    // updated_at 由 DB TXT_NOW 自管（写入 None、回读 Some），归一后逐列等值。
    let expected = BookRow {
        updated_at: read.updated_at.clone(),
        ..rows[0].clone()
    };
    assert_eq!(read, expected, "除 DB 自管 updated_at 外全列一致");
    assert!(get_book(&pool, "nope").await.unwrap().is_none());
    assert_eq!(list_books(&pool, 2, 0).await.unwrap().len(), 2);
    assert_eq!(list_books(&pool, 2, 3).await.unwrap().len(), 1);
    assert_eq!(search_books(&pool, "夜", 10, 0).await.unwrap().len(), 3);
    assert_eq!(list_by_author(&pool, "夜鹿").await.unwrap().len(), 2);
    assert_eq!(list_by_user(&pool, "u1").await.unwrap().len(), 3);
    assert_eq!(list_by_user(&pool, "u2").await.unwrap().len(), 1);
    // D-BOO-02 上传前本地预检：同 user_id 近似命中；跨用户/异 format 不误判。
    assert_eq!(
        find_upload_duplicate(&pool, "u1", "夜行", "pdf", 4096)
            .await
            .unwrap()
            .map(|b| b.id),
        Some("b1".to_string())
    );
    assert!(
        find_upload_duplicate(&pool, "u2", "夜行", "pdf", 4096)
            .await
            .unwrap()
            .is_none(),
        "客户端只做同属主近似（纠偏服务端跨用户误 409）"
    );
    // LWW：未来 stamp 落库后无 stamp 刷新不回退（MAX 单调不减）。
    let future = BookRow {
        updated_at: Some("2030-01-01T00:00:00.000Z".into()),
        ..book("b5", "远客", Some("周迅"), "epub")
    };
    upsert_books(&pool, &[future]).await.unwrap();
    upsert_books(&pool, &[book("b5", "远客", Some("周迅"), "epub")])
        .await
        .unwrap();
    assert_eq!(
        get_book(&pool, "b5")
            .await
            .unwrap()
            .unwrap()
            .updated_at
            .as_deref(),
        Some("2030-01-01T00:00:00.000Z")
    );
    // BOO-25 offline 标记 + soft_delete（列表排除、get 仍可见 tombstone）。
    assert_eq!(set_offline(&pool, "b1", true).await.unwrap(), 1);
    assert!(get_book(&pool, "b1").await.unwrap().unwrap().offline);
    assert_eq!(book_soft_delete(&pool, "b1").await.unwrap(), 1);
    assert_eq!(book_soft_delete(&pool, "b1").await.unwrap(), 0);
    assert_eq!(list_books(&pool, 10, 0).await.unwrap().len(), 4);
    assert!(get_book(&pool, "b1").await.unwrap().unwrap().deleted);

    // ====== items 视图六列契约（COM-04/COM-11；domain='book'）======
    let item: (String, String, String, Option<String>, String, bool) = sqlx::query_as(
        "SELECT id, title, domain, cover_thumb_id, updated_at, deleted FROM items WHERE id = ?",
    )
    .bind("b2")
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(item.0, "b2");
    assert_eq!(item.1, "夜灯");
    assert_eq!(item.2, "book");
    assert!(!item.5);
    // 派生视图 v_books_by_author 三列（author/book_count/first_added）。
    // 口径=03 卷读路径 SQL 目录「作者分组」原句：SELECT author,book_count FROM
    // v_books_by_author ORDER BY book_count DESC —— DB 层用户无关（D-BOO-01：属主过滤
    // 归业务层兜底）；视图 WHERE deleted = 0 AND author IS NOT NULL 已排 deleted 与空 author。
    let groups = list_author_groups(&pool).await.unwrap();
    assert_eq!(
        groups.len(),
        3,
        "夜鹿（b1 软删后仅 b2）/ 别人（u2 共享库呈现）/ 周迅；b3 空 author 不入"
    );
    // book_count 全 1 → ORDER BY book_count DESC, author（BINARY 字节序：别<周<夜）。
    assert_eq!(groups[0].author, "别人");
    assert_eq!(groups[1].author, "周迅");
    assert_eq!(groups[2].author, "夜鹿");
    assert!(groups.iter().all(|g| g.book_count == 1));
    assert_eq!(
        groups[2].first_added.as_deref(),
        Some("2026-10-01T00:00:00.000Z")
    );

    // ====== 书签/笔记：本地优先、position 不透明串原样存取 ======
    let mark = BookmarkRow {
        id: "m1".into(),
        user_id: "u1".into(),
        book_id: "b2".into(),
        kind: "bookmark".into(),
        position: Some("epubcfi(/2/4/10)".into()),
        note: None,
        color: None,
        deleted_at: None,
        created_at: None,
        updated_at: None,
    };
    assert_eq!(upsert_bookmark(&pool, &mark).await.unwrap(), 1);
    assert_eq!(
        get_bookmark(&pool, "m1")
            .await
            .unwrap()
            .unwrap()
            .position
            .as_deref(),
        Some("epubcfi(/2/4/10)"),
        "BOO-G03 无语义标定→原样存取不解析"
    );
    assert_eq!(list_bookmarks_by_book(&pool, "b2").await.unwrap().len(), 1);
    assert_eq!(bookmark_soft_delete(&pool, "u1", "m1").await.unwrap(), 1);
    assert!(list_bookmarks_by_book(&pool, "b2")
        .await
        .unwrap()
        .is_empty());
    assert!(get_bookmark(&pool, "m1")
        .await
        .unwrap()
        .unwrap()
        .deleted_at
        .is_some());

    // ====== 想读清单：幂等判重（本地优先、不入 outbox）======
    assert_eq!(add_want(&pool, "u1", "b2").await.unwrap(), 1);
    assert_eq!(
        add_want(&pool, "u1", "b2").await.unwrap(),
        0,
        "重复想读静默"
    );
    assert!(is_want(&pool, "u1", "b2").await.unwrap());
    assert_eq!(list_wants(&pool, "u1").await.unwrap().len(), 1);
    assert_eq!(remove_want(&pool, "u1", "b2").await.unwrap(), 1);
    assert_eq!(remove_want(&pool, "u1", "b2").await.unwrap(), 0);

    // ====== 下载状态机：queued→downloading→done + 翻镜像 offline ======
    upsert_download(&pool, &task("d1", "b2")).await.unwrap();
    assert_eq!(set_stage(&pool, "d1", "downloading").await.unwrap(), 1);
    assert_eq!(
        update_progress(&pool, "d1", 2048, Some(4096))
            .await
            .unwrap(),
        1
    );
    // 同库同事务（P1）：任务态收敛 + 镜像 offline 翻转一次提交。
    let mut tx = pool.begin().await.unwrap();
    let flipped = complete_download(&mut *tx, "d1", Some("cache/downloads/b2.epub"))
        .await
        .unwrap();
    assert_eq!(flipped.as_deref(), Some("b2"), "RETURNING book_id");
    set_offline(&mut *tx, "b2", true).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(
        get_download(&pool, "d1").await.unwrap().unwrap().stage,
        "done"
    );
    assert!(
        get_book(&pool, "b2").await.unwrap().unwrap().offline,
        "done 翻镜像标记"
    );
    assert_eq!(list_by_stage(&pool, "done", 10).await.unwrap().len(), 1);
    // 失败重试：failed→downloading + retry+1 + error 落库（禁夹带 local_path）。
    upsert_download(&pool, &task("d2", "b3")).await.unwrap();
    assert_eq!(set_error(&pool, "d2", "connection reset").await.unwrap(), 1);
    assert_eq!(set_stage(&pool, "d2", "downloading").await.unwrap(), 1);
    let retried = get_download(&pool, "d2").await.unwrap().unwrap();
    assert_eq!(retried.retry, 1);
    assert_eq!(retried.error.as_deref(), Some("connection reset"));

    // ====== sync_outbox 生命周期（当前无登记同步实体，只钉预建表契约）======
    let o1 = outbox_enqueue(
        &pool,
        "book",
        "b5",
        "upsert",
        Some("{\"title\":\"远客\"}"),
        1,
        Some(0),
    )
    .await
    .unwrap();
    let o2 = outbox_enqueue(&pool, "book", "b6", "delete", None, 2, None)
        .await
        .unwrap();
    assert!(o1 < o2);
    let pending = outbox_list_pending(&pool, 10).await.unwrap();
    assert_eq!(pending.len(), 2);
    assert_eq!(pending[1].op, "delete");
    assert_eq!(pending[1].payload, None);
    assert_eq!(outbox_mark_pushed(&pool, &[o1]).await.unwrap(), 1);
    assert_eq!(outbox_mark_pushed(&pool, &[o1]).await.unwrap(), 0);
    assert_eq!(outbox_mark_pushed(&pool, &[]).await.unwrap(), 0);
    assert_eq!(outbox_list_pending(&pool, 10).await.unwrap().len(), 1);
    assert_eq!(outbox_mark_attempt(&pool, o2, "timeout").await.unwrap(), 1);
    assert_eq!(outbox_list_pending(&pool, 10).await.unwrap()[0].attempts, 1);
    // 非法 op 触发 CHECK 拒收，不损伤库。
    assert!(outbox_enqueue(&pool, "book", "b9", "merge", None, 9, None)
        .await
        .is_err());

    assert_eq!(quick_check(&pool).await.unwrap(), "ok");
}

/// DDL 内省（自身机校，与主理人期望集互为独立双轨）：8 对象名册逐名在册 +
/// PRAGMA table_info 列序（books 14 / bookmarks 10 / book_wants 4 / book_downloads 11 /
/// sync_outbox 14）+ index_list 索引名册 + CHECK 闭集 + 视图列数 + 反向红线断言。
#[tokio::test]
async fn book_db_ddl_introspection() {
    let pool = pool().await;

    // ====== 对象名册恰 8 个（4 表 + 2 视图 + sync_outbox + schema_version）======
    let names: [(&str, &str); 8] = [
        ("books", "table"),
        ("bookmarks", "table"),
        ("book_wants", "table"),
        ("book_downloads", "table"),
        ("v_books_by_author", "view"),
        ("items", "view"),
        ("sync_outbox", "table"),
        ("schema_version", "table"),
    ];
    for (name, kind) in names {
        let n: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM sqlite_master WHERE type = ? AND name = ?")
                .bind(kind)
                .bind(name)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(n, 1, "对象 {name}（{kind}）应在册");
    }
    let total: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM sqlite_master WHERE name NOT LIKE 'sqlite_%' \
             AND name != '_sqlx_migrations'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    // 8 对象 + 8 个命名索引（books 4 / bookmarks 2 / book_wants 0 / book_downloads 2 /
    // sync_outbox 2）+ 3 个隐式索引（两处复合 PK/唯一 + AUTOINCREMENT 无隐式）。
    let idx: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'index' AND sql IS NOT NULL",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(idx, 10, "10 条显式 CREATE INDEX");
    assert_eq!(total, 18, "8 对象 + 10 显式索引");

    // ====== PRAGMA table_info 列序逐表断言 ======
    let cols = |pool: &sqlx::SqlitePool, table: &str| {
        let pool = pool.clone();
        let table = table.to_string();
        async move {
            sqlx::query_scalar::<sqlx::Sqlite, String>(&format!(
                "SELECT name FROM pragma_table_info('{table}')"
            ))
            .fetch_all(&pool)
            .await
            .unwrap()
        }
    };
    assert_eq!(
        cols(&pool, "books").await,
        vec![
            "id",
            "user_id",
            "title",
            "author",
            "format",
            "object_key",
            "file_size",
            "offline",
            "cover_thumb_id",
            "deleted",
            "deleted_at",
            "fetched_at",
            "created_at",
            "updated_at",
        ],
        "books 14 列（含 fetched_at）"
    );
    assert_eq!(
        cols(&pool, "bookmarks").await,
        vec![
            "id",
            "user_id",
            "book_id",
            "kind",
            "position",
            "note",
            "color",
            "deleted_at",
            "created_at",
            "updated_at",
        ],
        "bookmarks 10 列"
    );
    assert_eq!(
        cols(&pool, "book_wants").await,
        vec!["user_id", "book_id", "created_at", "updated_at"],
        "book_wants 4 列 + PK(user_id, book_id)"
    );
    assert_eq!(
        cols(&pool, "book_downloads").await,
        vec![
            "id",
            "user_id",
            "book_id",
            "stage",
            "bytes_done",
            "file_size",
            "local_path",
            "error",
            "retry",
            "created_at",
            "updated_at",
        ],
        "book_downloads 11 列"
    );
    assert_eq!(
        cols(&pool, "sync_outbox").await,
        vec![
            "id",
            "entity_type",
            "entity_id",
            "op",
            "payload",
            "payload_version",
            "client_seq",
            "base_cursor",
            "pushed",
            "attempts",
            "last_error",
            "force_flag",
            "batch_id",
            "created_at",
        ],
        "sync_outbox 恰 §5.1 十四列"
    );
    assert_eq!(
        cols(&pool, "items").await,
        vec![
            "id",
            "title",
            "domain",
            "cover_thumb_id",
            "updated_at",
            "deleted"
        ],
        "items 视图恰六列"
    );
    assert_eq!(
        cols(&pool, "v_books_by_author").await,
        vec!["author", "book_count", "first_added"],
        "v_books_by_author 恰三列"
    );

    // ====== TXT_NOW 全形式：created_at/updated_at 显式 NOT NULL；deleted_at/applied_at 可空 ======
    for (table, col) in [
        ("books", "created_at"),
        ("books", "updated_at"),
        ("books", "fetched_at"),
        ("bookmarks", "created_at"),
        ("bookmarks", "updated_at"),
        ("book_wants", "created_at"),
        ("book_wants", "updated_at"),
        ("book_downloads", "created_at"),
        ("book_downloads", "updated_at"),
        ("sync_outbox", "created_at"),
    ] {
        let (notnull, dflt): (i64, Option<String>) = sqlx::query_as(
            "SELECT \"notnull\", dflt_value FROM pragma_table_info(?) WHERE name = ?",
        )
        .bind(table)
        .bind(col)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(notnull, 1, "{table}.{col} 应 NOT NULL");
        assert!(
            dflt.as_deref().is_some_and(|d| d.contains("strftime")),
            "{table}.{col} 应有 TXT_NOW DEFAULT，实得 {dflt:?}"
        );
    }
    for (table, col) in [
        ("books", "deleted_at"),
        ("bookmarks", "deleted_at"),
        ("schema_version", "applied_at"),
    ] {
        let notnull: i64 =
            sqlx::query_scalar("SELECT \"notnull\" FROM pragma_table_info(?) WHERE name = ?")
                .bind(table)
                .bind(col)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(notnull, 0, "{table}.{col} 应可空");
    }

    // ====== index_list 索引名册（命名索引逐表清点）======
    let index_names = |pool: &sqlx::SqlitePool, table: &str| {
        let pool = pool.clone();
        let table = table.to_string();
        async move {
            let rows: Vec<(String,)> =
                sqlx::query_as("SELECT name FROM pragma_index_list(?) WHERE origin != 'pk'")
                    .bind(&table)
                    .fetch_all(&pool)
                    .await
                    .unwrap();
            // PRAGMA index_list 不保证返回顺序，排序后断言名册。
            let mut names = rows.into_iter().map(|(n,)| n).collect::<Vec<_>>();
            names.sort();
            names
        }
    };
    assert_eq!(
        index_names(&pool, "books").await,
        vec![
            "idx_book_author",
            "idx_book_fmt",
            "idx_book_title",
            "idx_book_user"
        ],
        "books 4 索引"
    );
    assert_eq!(
        index_names(&pool, "bookmarks").await,
        vec!["idx_bookmark_book", "idx_bookmark_user"],
        "bookmarks 2 索引"
    );
    assert_eq!(
        index_names(&pool, "book_downloads").await,
        vec!["idx_book_dl_stage", "idx_book_dl_user"],
        "book_downloads 2 索引"
    );
    assert_eq!(
        index_names(&pool, "sync_outbox").await,
        vec!["idx_outbox_entity", "idx_outbox_pending"],
        "sync_outbox 2 索引（§5.1 同款）"
    );
    // book_wants 无二级索引（PK(user_id,book_id) 即复合主键，origin='pk'）。
    assert!(index_names(&pool, "book_wants").await.is_empty());

    // ====== CHECK 闭集（sqlite_master sql 原文断言）======
    let ddl = |pool: &sqlx::SqlitePool, name: &str| {
        let pool = pool.clone();
        let name = name.to_string();
        async move {
            sqlx::query_scalar("SELECT sql FROM sqlite_master WHERE name = ?")
                .bind(&name)
                .fetch_one(&pool)
                .await
                .unwrap()
        }
    };
    let books_ddl: String = ddl(&pool, "books").await;
    assert!(
        books_ddl.contains("CHECK(format IN ('pdf','epub'))"),
        "books.format 恰闭集两值"
    );
    assert!(
        !books_ddl.contains("'cbz'"),
        "books.format CHECK 闭集恰 pdf/epub 两值、无 cbz 第三取值（注释文字提及不算值）"
    );
    let dl_ddl: String = ddl(&pool, "book_downloads").await;
    assert!(
        dl_ddl.contains("CHECK(stage IN ('queued','downloading','done','failed'))"),
        "book_downloads.stage 恰四值"
    );
    let mark_ddl: String = ddl(&pool, "bookmarks").await;
    assert!(
        mark_ddl.contains("CHECK(kind IN ('bookmark','note'))"),
        "bookmarks.kind 恰两值"
    );
    let outbox_ddl: String = ddl(&pool, "sync_outbox").await;
    assert!(
        outbox_ddl.contains("CHECK(op IN ('upsert','delete'))"),
        "sync_outbox.op 恰两值"
    );
    assert!(
        !outbox_ddl.contains("CHECK(entity_type"),
        "entity_type 无白名单 CHECK（实体由调用方传入，ADR 后登记）"
    );
    let items_ddl: String = ddl(&pool, "items").await;
    assert!(
        items_ddl.contains("'book' AS domain"),
        "items domain 字面 'book'"
    );
    let va_ddl: String = ddl(&pool, "v_books_by_author").await;
    assert!(va_ddl.contains("GROUP BY author"), "派生视图按 author 分组");
    assert!(va_ddl.contains("WHERE deleted = 0"), "排 deleted");

    // ====== 红线反向断言：参考稿列零出现 / 无第二唯一约束 / 关键表禁建 ======
    for forbidden in [
        "series",
        "isbn",
        "publisher",
        "published_year",
        "page_count",
        "cover_key",
        "genres",
        "tags",
        "reading_progress",
    ] {
        assert!(
            !books_ddl.contains(forbidden),
            "books 禁出现参考稿列 {forbidden}"
        );
    }
    for obj in ["reading_progress", "authors", "sync_state"] {
        let n: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?",
        )
        .bind(obj)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(
            n, 0,
            "禁建 {obj}（进度=meta.db §3.2 / authors 派生 / 游标归 meta.db）"
        );
    }
    // 无第二唯一约束：书无重复实体 → books 无 UNIQUE 二级索引（PK 除外）。
    let books_unique: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM pragma_index_list('books') WHERE \"unique\" = 1 AND origin = 'c'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(books_unique, 0, "books 无 CREATE 级 UNIQUE 二级约束");
    let marks_unique: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM pragma_index_list('bookmarks') WHERE \"unique\" = 1 AND origin = 'c'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(marks_unique, 0, "bookmarks 无 UNIQUE 二级约束");
    // schema_version 单镜像行固定 'book'。
    let sv: Vec<(String, i64)> = sqlx::query_as("SELECT db_name, version FROM schema_version")
        .fetch_all(&pool)
        .await
        .unwrap();
    assert_eq!(sv, vec![("book".to_string(), 1)]);

    assert_eq!(quick_check(&pool).await.unwrap(), "ok");
}

/// CHECK 闭集负例矩阵：format/stage/kind/op 越界拒 + 上传预检不误判 + 想读判重静默 +
/// 非法状态迁移拒收；拒绝均不损伤库（quick_check ok）。
#[tokio::test]
async fn book_db_greenfield_negative() {
    let pool = pool().await;

    // 负例 1：books.format 非 {pdf,epub} 闭集（含 cbz）。
    assert!(upsert_books(
        &pool,
        &[BookRow {
            format: "mobi".into(),
            ..book("bad1", "坏格式", None, "mobi")
        }],
    )
    .await
    .is_err());
    assert!(upsert_books(
        &pool,
        &[BookRow {
            format: "cbz".into(),
            ..book("bad2", "漫画", None, "cbz")
        }],
    )
    .await
    .is_err());
    assert!(get_book(&pool, "bad1").await.unwrap().is_none());

    // 负例 2：book_downloads.stage 非四值闭集。
    assert!(upsert_download(
        &pool,
        &DownloadRow {
            stage: "paused".into(),
            ..task("bad3", "b1")
        },
    )
    .await
    .is_err());
    assert!(get_download(&pool, "bad3").await.unwrap().is_none());

    // 负例 3：bookmarks.kind 非 {bookmark,note} 闭集。
    assert!(upsert_bookmark(
        &pool,
        &BookmarkRow {
            kind: "highlight".into(),
            ..BookmarkRow {
                id: "bad4".into(),
                user_id: "u1".into(),
                book_id: "b1".into(),
                kind: "highlight".into(),
                position: None,
                note: None,
                color: None,
                deleted_at: None,
                created_at: None,
                updated_at: None,
            }
        },
    )
    .await
    .is_err());
    assert!(get_bookmark(&pool, "bad4").await.unwrap().is_none());

    // 负例 4：sync_outbox.op 非 {upsert,delete} 闭集。
    assert!(outbox_enqueue(&pool, "book", "b9", "merge", None, 1, None)
        .await
        .is_err());

    // 负例 5：非法状态迁移（queued→done 跳步 / done→downloading 倒退）仓储层拒收。
    upsert_download(&pool, &task("d1", "b1")).await.unwrap();
    assert_eq!(
        set_stage(&pool, "d1", "done").await.unwrap(),
        0,
        "queued 不得跳步直达 done"
    );
    assert_eq!(set_stage(&pool, "d1", "downloading").await.unwrap(), 1);
    assert_eq!(
        set_stage(&pool, "d1", "queued").await.unwrap(),
        0,
        "downloading 不得回退 queued"
    );
    assert_eq!(
        get_download(&pool, "d1").await.unwrap().unwrap().stage,
        "downloading"
    );

    // 拒绝不损伤库。
    assert_eq!(quick_check(&pool).await.unwrap(), "ok");
}

/// schema_version 可读镜像固定 'book' + set 覆写 + user_version 权威不动 + 快速检查。
#[tokio::test]
async fn book_db_schema_mirror_and_quick_check() {
    let pool = pool().await;
    let (db, version) = get_schema_mirror(&pool).await.unwrap().unwrap();
    assert_eq!(db, "book");
    assert_eq!(version, 1);
    set_schema_mirror(&pool, 9, "smoke override").await.unwrap();
    assert_eq!(get_schema_mirror(&pool).await.unwrap().unwrap().1, 9);
    set_schema_mirror(&pool, 1, "book 0001_init").await.unwrap();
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

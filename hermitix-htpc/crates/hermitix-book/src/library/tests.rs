#![cfg(test)]
use super::common::*;
use super::dto::*;
use super::projection::*;
#[allow(unused_imports)]
use super::*;
#[allow(unused_imports)]
use crate::client::{BookClient, BookError};
#[allow(unused_imports)]
use crate::db::{
    books::{self, AuthorGroup, BookRow},
    wants::{self, WantRow},
};
#[allow(unused_imports)]
use hermitix_net::{Queue, UserInfo};
#[allow(unused_imports)]
use serde::Deserialize;
#[allow(unused_imports)]
use sqlx::SqlitePool;
#[allow(unused_imports)]
use std::path::Path;
#[allow(unused_imports)]
use tokio::fs;

#[allow(unused_imports)]
use super::*;
#[allow(unused_imports)]
use crate::db::run_migrations;

async fn pool() -> SqlitePool {
    let pool = crate::db::connect("sqlite::memory:").await.unwrap();
    run_migrations(&pool).await.unwrap();
    pool
}

/// mockito server + 已登录客户端（Bearer 由 TokenStore 注入，mock 不校验令牌；
/// user_id=u1 供上传/dedup 与想读清单的 current_user_id 溯源）。
async fn logged_client(server: &mockito::Server) -> BookClient {
    let client = BookClient::connect(server.url().as_str())
        .await
        .expect("client");
    client
        .tokens()
        .apply(
            String::from("at-test"),
            Some(String::from("rt-test")),
            3600,
            Some(UserInfo {
                user_id: String::from("u1"),
                username: String::from("tester"),
                ..Default::default()
            }),
        )
        .await;
    client
}

/// Host 信封（net parse_host_envelope：成功 code="ok"，data=业务体）。
fn envelope(data: serde_json::Value) -> String {
    serde_json::json!({"code":"ok","message":"","traceId":"t-book","data":data}).to_string()
}

/// Host 错误信封（失败态：大写错误码 + message + traceId，04 §2.1）。
fn err_envelope(code: &str, message: &str) -> String {
    serde_json::json!({"code":code,"message":message,"traceId":"t-book-err"}).to_string()
}

fn book_row(id: &str, title: &str, author: Option<&str>, format: &str, size: i64) -> BookRow {
    BookRow {
        id: id.into(),
        user_id: "u1".into(),
        title: title.into(),
        author: author.map(str::to_string),
        format: format.into(),
        object_key: format!("books/{id}.{format}"),
        file_size: size,
        offline: false,
        cover_thumb_id: None,
        created_at: Some("2026-10-01T00:00:00.000Z".into()),
        updated_at: None,
        deleted: false,
        deleted_at: None,
    }
}

fn book_dto_json(
    id: &str,
    title: &str,
    author: Option<&str>,
    format: &str,
    size: i64,
) -> serde_json::Value {
    serde_json::json!({
        "id": id,
        "userId": "u1",
        "title": title,
        "author": author,
        "format": format,
        "objectKey": format!("books/{id}.{format}"),
        "fileSize": size,
        "createdAt": "2026-11-29T10:00:00.000Z"
    })
}

/// 临时目录落盘 fixture（C 盘临时目录禁令 R8：tempdir_in 落政策目录
/// hermitix_core::tmp（解析序 HERMITIX_TMPDIR→exe 祖先 target/tmp→相对 tmp，
/// 故意不含 OS temp）；TempDir drop 即清理，本测试只用相对文件名语义）。
fn temp_fixture(name: &str, bytes: &[u8]) -> (tempfile::TempDir, std::path::PathBuf) {
    let dir = tempfile::tempdir_in(hermitix_core::tmp::unique("book-upload-fixture"))
        .expect("tempdir in policy dir");
    let path = dir.path().join(name);
    std::fs::write(&path, bytes).expect("write fixture");
    (dir, path)
}

/// 纯函数：validate_id 空白拒收 + trim 归一（本地前置收敛省必败往返）。
#[test]
fn validate_id_rejects_blank_and_trims() {
    assert_eq!(validate_id("  b1 ", "书籍").unwrap(), "b1");
    assert!(matches!(
        validate_id("   ", "书籍"),
        Err(BookError::Validation(_))
    ));
    assert!(matches!(
        validate_id("", "书籍"),
        Err(BookError::Validation(_))
    ));
}

/// 格式归一矩阵：trim+小写 → pdf/epub；其余（cbz/txt/空）越界返 None
/// （DB CHECK 与服务端 normalizeFormat 两端同集）。
#[test]
fn normalize_format_lowercases_and_closes() {
    assert_eq!(normalize_format("pdf"), Some("pdf"));
    assert_eq!(normalize_format("PDF"), Some("pdf"));
    assert_eq!(normalize_format(" Epub "), Some("epub"));
    assert_eq!(normalize_format("cbz"), None);
    assert_eq!(normalize_format("txt"), None);
    assert_eq!(normalize_format(""), None);
    assert_eq!(normalize_format("  "), None);
}

/// 本地预检矩阵：题名/格式/空文件/超限全拒；恰达上限与未知体积放行；
/// 拒绝文案禁带 file_path（§9 纪律：只含格式/字节数）。
#[test]
fn local_precheck_matrix() {
    assert_eq!(
        local_precheck("", "pdf", Some(10)),
        Some(LocalReject::BlankTitle)
    );
    assert_eq!(
        local_precheck("   ", "pdf", None),
        Some(LocalReject::BlankTitle)
    );
    assert_eq!(
        local_precheck("三体", "cbz", Some(10)),
        Some(LocalReject::BadFormat("cbz".into()))
    );
    assert_eq!(
        local_precheck("三体", "", None),
        Some(LocalReject::BadFormat(String::new()))
    );
    assert_eq!(
        local_precheck("三体", "pdf", Some(0)),
        Some(LocalReject::EmptyFile)
    );
    assert_eq!(
        local_precheck("三体", "pdf", Some(MAX_UPLOAD_BYTES + 1)),
        Some(LocalReject::TooLarge(MAX_UPLOAD_BYTES + 1))
    );
    assert_eq!(local_precheck("三体", "pdf", Some(MAX_UPLOAD_BYTES)), None);
    assert_eq!(local_precheck("三体", "epub", None), None, "未知体积放行");
    // 文案精确钉死（§9 纪律：只含格式/字节数，无路径可能）。
    assert_eq!(
        LocalReject::BadFormat("cbz".into()).to_string(),
        "不支持的书籍格式（仅 pdf/epub）: cbz"
    );
    assert_eq!(
        LocalReject::TooLarge(MAX_UPLOAD_BYTES + 1).to_string(),
        format!("书籍文件超过 100MB 上限（{} 字节）", MAX_UPLOAD_BYTES + 1)
    );
}

/// DTO→镜像行：服务端八列整体覆写（author 空串归一 None）；本地列
/// offline/cover_thumb_id/deleted/deleted_at 保留既有值，镜像刷新不清除。
#[test]
fn book_from_dto_preserves_local_columns() {
    let mut existing = book_row("b1", "旧标题", Some("夜鹿"), "pdf", 4096);
    existing.offline = true;
    existing.cover_thumb_id = Some("cover-b1".into());
    existing.deleted = true;
    existing.deleted_at = Some("2026-11-01T00:00:00.000Z".into());
    let dto: BookDto =
        serde_json::from_value(book_dto_json("b1", "新标题", Some(""), "epub", 99)).unwrap();
    let row = book_from_dto(&dto, Some(&existing));
    assert_eq!(row.title, "新标题", "服务端列覆写");
    assert_eq!(row.format, "epub");
    assert_eq!(row.file_size, 99);
    assert_eq!(row.author, None, "空串 author 归一 None（不入作者分组）");
    assert!(row.offline, "BOO-25 本地 offline 列保留");
    assert_eq!(row.cover_thumb_id.as_deref(), Some("cover-b1"));
    assert!(row.deleted, "本地 tombstone 保留");
    assert_eq!(row.deleted_at.as_deref(), Some("2026-11-01T00:00:00.000Z"));
    // 无既有行 → 本地列缺省。
    let fresh = book_from_dto(&dto, None);
    assert!(!fresh.offline && fresh.cover_thumb_id.is_none() && !fresh.deleted);
    assert_eq!(fresh.author, None);
}

/// 上传 happy 路径：本地预检放行 → raw octet-stream + query 三元组 →
/// 200 Book 实体 upsert 镜像并回读落库行（format 大写归一小写）。
#[tokio::test]
async fn upload_book_upserts_returned_entity() {
    let mut server = mockito::Server::new_async().await;
    let body_bytes = b"PK\x03\x04fake-epub-bytes";
    let m = server
        .mock("POST", "/api/books/upload")
        .match_query(mockito::Matcher::AllOf(vec![
            mockito::Matcher::UrlEncoded("title".into(), "三体".into()),
            mockito::Matcher::UrlEncoded("author".into(), "刘慈欣".into()),
            mockito::Matcher::UrlEncoded("format".into(), "epub".into()),
        ]))
        .match_body(mockito::Matcher::Exact(
            String::from_utf8_lossy(body_bytes).into_owned(),
        ))
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(envelope(book_dto_json(
            "b1",
            "三体",
            Some("刘慈欣"),
            "epub",
            body_bytes.len() as i64,
        )))
        .expect(1)
        .create_async()
        .await;
    let client = logged_client(&server).await;
    let p = pool().await;
    let (_dir, path) = temp_fixture("santi.epub", body_bytes);
    let row = upload_book(&client, &p, "三体", Some("刘慈欣"), "EPUB", &path)
        .await
        .expect("upload 回 200 Book 实体");
    assert_eq!(row.id, "b1");
    assert_eq!(row.format, "epub", "format 归一小写后上传与落库");
    assert_eq!(row.file_size, body_bytes.len() as i64);
    // 镜像落库（本地列缺省态）。
    let stored = books::get_book(&p, "b1").await.unwrap().expect("应落库");
    assert_eq!(stored.title, "三体");
    assert!(!stored.offline && stored.cover_thumb_id.is_none() && !stored.deleted);
    m.assert_async().await;
}

/// 上传文件缺失：本地预检放行（metadata 取不到）→ 开文件失败落 Internal
/// （本地语义，不触网）；§9 文案禁带路径。零 mock 服务器佐证无往返。
#[tokio::test]
async fn upload_book_missing_file_maps_internal_without_path() {
    let server = mockito::Server::new_async().await;
    let client = logged_client(&server).await;
    let p = pool().await;
    let dir = tempfile::tempdir_in(hermitix_core::tmp::unique("book-upload-fixture"))
        .expect("tempdir in policy dir");
    let ghost = dir.path().join("ghost.epub");
    let err = upload_book(&client, &p, "三体", Some("刘慈欣"), "epub", &ghost)
        .await
        .expect_err("文件不存在应本地失败");
    match err {
        BookError::Internal(msg) => {
            assert_eq!(msg, "本地书籍文件不可读", "§9：只报语义");
            assert!(!msg.contains("ghost"), "§9：文案不带路径: {msg}");
        }
        other => panic!("应落 Internal，实为 {other:?}"),
    }
}

/// 上传 author 可空：None → 空串传参（服务端 requireNonBlank 不含 author）；
/// 回包 author null → 镜像 None。
#[tokio::test]
async fn upload_book_author_optional_empty_param() {
    let mut server = mockito::Server::new_async().await;
    let m = server
        .mock("POST", "/api/books/upload")
        .match_query(mockito::Matcher::AllOf(vec![
            mockito::Matcher::UrlEncoded("title".into(), "无名之书".into()),
            mockito::Matcher::UrlEncoded("author".into(), "".into()),
            mockito::Matcher::UrlEncoded("format".into(), "pdf".into()),
        ]))
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(envelope(book_dto_json("b9", "无名之书", None, "pdf", 12)))
        .expect(1)
        .create_async()
        .await;
    let client = logged_client(&server).await;
    let p = pool().await;
    let (_dir, path) = temp_fixture("anon.pdf", b"%PDF-1.7 fake");
    let row = upload_book(&client, &p, "无名之书", None, "pdf", &path)
        .await
        .expect("author 可空应放行");
    assert_eq!(row.author, None);
    m.assert_async().await;
}

/// D-BOO-02 服务端 409 跨用户误冲突 → Conflict 文案兜底「重命名或换格式重试」。
#[tokio::test]
async fn upload_book_conflict_409_maps_hint() {
    let mut server = mockito::Server::new_async().await;
    let m = server
        .mock("POST", "/api/books/upload")
        // mockito path 匹配走 path_and_query（含 query）：无 match_query 时带
        // query 的请求不匹配而落 501——本测试关注 409 映射，query 任意。
        .match_query(mockito::Matcher::Any)
        .with_status(409)
        .with_header("content-type", "application/json")
        .with_body(err_envelope("CONFLICT", "同名同大小的书已存在: other"))
        .expect(1)
        .create_async()
        .await;
    let client = logged_client(&server).await;
    let p = pool().await;
    let (_dir, path) = temp_fixture("dup.epub", b"PK\x03\x04dup");
    let err = upload_book(&client, &p, "三体", Some("刘慈欣"), "epub", &path)
        .await
        .expect_err("dedup 命中应 409");
    assert!(
        matches!(err, BookError::Conflict(ref m) if m.contains("重命名或换格式重试")),
        "实际: {err:?}"
    );
    m.assert_async().await;
}

/// D-BOO-02 本地 dedup 预检：同 user_id 下 title+format+file_size 近似命中 →
/// 发请求前即拒（零 mock 服务器佐证无往返）；换 format/体积不命中。
#[tokio::test]
async fn upload_book_local_dedup_blocks_before_request() {
    let server = mockito::Server::new_async().await; // 零 mock：若发请求必落非 200
    let client = logged_client(&server).await;
    let p = pool().await;
    let bytes = b"PK\x03\x04same-bytes";
    books::upsert_books(
        &p,
        &[book_row(
            "b1",
            "三体",
            Some("刘慈欣"),
            "epub",
            bytes.len() as i64,
        )],
    )
    .await
    .unwrap();
    let (_dir, path) = temp_fixture("same.epub", bytes);
    let err = upload_book(&client, &p, "三体", Some("刘慈欣"), "epub", &path)
        .await
        .expect_err("本地 dedup 应先行拦截");
    assert!(
        matches!(err, BookError::Conflict(ref m) if m.contains("重命名或换格式重试")),
        "实际: {err:?}"
    );
    // 同题名换格式不算近似（预检放行 → 发请求 → 零 mock 落非 200 错误，非 Conflict）。
    let (_dir2, path2) = temp_fixture("same.pdf", bytes);
    let err2 = upload_book(&client, &p, "三体", Some("刘慈欣"), "pdf", &path2)
        .await
        .expect_err("无 mock 应失败");
    assert!(
        !matches!(err2, BookError::Conflict(_)),
        "换格式不该撞本地 dedup: {err2:?}"
    );
}

/// 上传本地预检先行拒：格式越界（cbz）/ 题名空白均在发请求前收敛
/// （零 mock 服务器佐证无往返）。
#[tokio::test]
async fn upload_book_local_precheck_rejects_before_request() {
    let server = mockito::Server::new_async().await;
    let client = logged_client(&server).await;
    let p = pool().await;
    let (_dir, path) = temp_fixture("comic.cbz", b"PK\x03\x04cbz");
    let err = upload_book(&client, &p, "漫画", None, "cbz", &path)
        .await
        .expect_err("cbz 不在 DDL 闭集");
    assert!(
        matches!(err, BookError::Validation(ref m) if m.contains("不支持的书籍格式")),
        "实际: {err:?}"
    );
    let err2 = upload_book(&client, &p, "   ", None, "pdf", &path)
        .await
        .expect_err("空白题名应拒");
    assert!(
        matches!(err2, BookError::Validation(ref m) if m.contains("题名")),
        "实际: {err2:?}"
    );
}

/// 书架滚动翻页：满批续翻、短批终止（无 total，BOO-G07/T-BOO-05）；
/// 返回累计 DTO 条数；镜像落库 + browse 读本地快照。
#[tokio::test]
async fn refresh_shelf_with_scrolls_until_short_batch() {
    let mut server = mockito::Server::new_async().await;
    let page1 = server
        .mock("GET", "/api/books")
        .match_query(mockito::Matcher::AllOf(vec![
            mockito::Matcher::UrlEncoded("limit".into(), "2".into()),
            mockito::Matcher::UrlEncoded("offset".into(), "0".into()),
        ]))
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(envelope(serde_json::json!({
            "items":[
                book_dto_json("b1","三体",Some("刘慈欣"),"epub",4242),
                book_dto_json("b2","黑暗森林",Some("刘慈欣"),"epub",5151)
            ],
            "limit":2,"offset":0
        })))
        .expect(1)
        .create_async()
        .await;
    let page2 = server
        .mock("GET", "/api/books")
        .match_query(mockito::Matcher::AllOf(vec![
            mockito::Matcher::UrlEncoded("limit".into(), "2".into()),
            mockito::Matcher::UrlEncoded("offset".into(), "2".into()),
        ]))
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(envelope(serde_json::json!({
            "items":[book_dto_json("b3","死神永生",Some("刘慈欣"),"epub",6810)],
            "limit":2,"offset":2
        })))
        .expect(1)
        .create_async()
        .await;
    let client = logged_client(&server).await;
    let p = pool().await;
    assert_eq!(refresh_shelf_with(&client, &p, None, 2).await.unwrap(), 3);
    let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM books")
        .fetch_one(&p)
        .await
        .unwrap();
    assert_eq!(n, 3, "镜像全量落库");
    // browse：刷新（默认步长 100 的请求无 mock 匹配→跳过）后读本地快照。
    let rows = browse_shelf(&client, &p, None).await.unwrap();
    assert_eq!(rows.len(), 3);
    // q 本地检索（title LIKE 兜底近似）。
    let hits = search_shelf_local(&p, "三体", 10, 0).await.unwrap();
    assert_eq!(hits.len(), 1);
    page1.assert_async().await;
    page2.assert_async().await;
}

/// 离线兜底：零 mock 服务器（刷新失败被跳过）→ browse 仍出本地快照，离线可读。
#[tokio::test]
async fn browse_shelf_offline_falls_back_to_local() {
    let server = mockito::Server::new_async().await;
    let client = logged_client(&server).await;
    let p = pool().await;
    books::upsert_books(
        &p,
        &[
            book_row("b1", "夜行", Some("夜鹿"), "pdf", 4096),
            book_row("b2", "黎明", None, "epub", 2048),
        ],
    )
    .await
    .unwrap();
    let rows = browse_shelf(&client, &p, None).await.unwrap();
    assert_eq!(rows.len(), 2);
    let hits = browse_shelf(&client, &p, Some("夜")).await.unwrap();
    assert_eq!(hits.len(), 1, "q 本地 title LIKE 兜底");
}

/// 单册浏览：在线 upsert 回读；空白 id 本地前置 Validation（不发请求）；
/// 离线（零 mock）回落本地镜像行。
#[tokio::test]
async fn browse_book_upserts_then_offline_fallback() {
    let mut server = mockito::Server::new_async().await;
    let m = server
        .mock("GET", "/api/books/b1")
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(envelope(book_dto_json(
            "b1",
            "三体",
            Some("刘慈欣"),
            "epub",
            4242,
        )))
        .expect(1)
        .create_async()
        .await;
    let client = logged_client(&server).await;
    let p = pool().await;
    // 空白 id 前置拒（不发请求；expect(1) 不受影响）。
    assert!(matches!(
        browse_book(&client, &p, "  ").await,
        Err(BookError::Validation(_))
    ));
    let row = browse_book(&client, &p, "b1").await.unwrap();
    assert_eq!(row.title, "三体");
    assert!(books::get_book(&p, "b1").await.unwrap().is_some());
    m.assert_async().await;
    // 离线：零 mock server + 同一 pool → 本地镜像行照出。
    let offline = mockito::Server::new_async().await;
    let client2 = logged_client(&offline).await;
    let row2 = browse_book(&client2, &p, "b1").await.unwrap();
    assert_eq!(row2.id, "b1");
}

/// 单册不存在（404 且本地无镜像）→ NotFound 上抛（不造行、不吞错）。
#[tokio::test]
async fn browse_book_not_found_propagates() {
    let mut server = mockito::Server::new_async().await;
    let m = server
        .mock("GET", "/api/books/ghost")
        .with_status(404)
        .with_header("content-type", "application/json")
        .with_body(err_envelope("NOT_FOUND", "书不存在: ghost"))
        .expect(1)
        .create_async()
        .await;
    let client = logged_client(&server).await;
    let p = pool().await;
    let err = browse_book(&client, &p, "ghost")
        .await
        .expect_err("不存在应上抛");
    assert!(matches!(err, BookError::NotFound(_)), "实际: {err:?}");
    m.assert_async().await;
}

/// 未登录 → current_user_id 报 Validation（不透出网络细节）。
#[tokio::test]
async fn current_user_id_requires_login() {
    let server = mockito::Server::new_async().await;
    let client = BookClient::connect(server.url().as_str())
        .await
        .expect("client");
    assert!(matches!(
        current_user_id(&client).await,
        Err(BookError::Validation(_))
    ));
}

/// 想读清单本地累积（BOO-24；端点 planned、不同步）：add 幂等 / is / list /
/// remove 幂等 + 用户隔离 + 空白 id 前置拒。
#[tokio::test]
async fn wants_crud_local_accumulation() {
    let server = mockito::Server::new_async().await;
    let client = logged_client(&server).await;
    let p = pool().await;
    assert!(!is_want(&p, "u1", "b1").await.unwrap());
    assert_eq!(add_want(&p, "u1", "b1").await.unwrap(), 1);
    assert_eq!(add_want(&p, "u1", "b1").await.unwrap(), 0, "重复想读静默");
    assert!(is_want(&p, "u1", "b1").await.unwrap());
    let rows = list_wants(&client, &p).await.unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].book_id, "b1");
    assert_eq!(add_want(&p, "u2", "b1").await.unwrap(), 1, "跨用户各一行");
    assert!(matches!(
        add_want(&p, "u1", "  ").await,
        Err(BookError::Validation(_))
    ));
    // is_want 同族口径：空白 id 也本地先行拒（不与 add/remove 二态）。
    assert!(matches!(
        is_want(&p, "u1", "  ").await,
        Err(BookError::Validation(_))
    ));
    assert_eq!(remove_want(&p, "u1", "b1").await.unwrap(), 1);
    assert_eq!(remove_want(&p, "u1", "b1").await.unwrap(), 0, "幂等");
    assert!(list_wants(&client, &p).await.unwrap().is_empty());
    assert!(is_want(&p, "u2", "b1").await.unwrap(), "不动他人行");
}

/// 作者分组本地派生视图读口：author 聚合 + 排除无 author/deleted
/// （暖缓存=镜像刷新后天然就绪，无独立刷新动作）。
#[tokio::test]
async fn author_groups_local_view_read() {
    let p = pool().await;
    books::upsert_books(
        &p,
        &[
            book_row("b1", "春序", Some("夜鹿"), "pdf", 4096),
            book_row("b2", "夏记", Some("夜鹿"), "epub", 2048),
            book_row("b3", "无名", None, "pdf", 1024),
        ],
    )
    .await
    .unwrap();
    books::soft_delete(&p, "b2").await.unwrap();
    let groups = list_author_groups(&p).await.unwrap();
    assert_eq!(groups.len(), 1, "无 author 不入分组、deleted 不入分组");
    assert_eq!(groups[0].author, "夜鹿");
    assert_eq!(groups[0].book_count, 1);
}

/// items 六列视图聚合读口：排 deleted、domain 恒 'book'、updated_at 倒序 +
/// id tiebreak；get_item 含 tombstone 行供 UI 兜底。
#[tokio::test]
async fn items_view_lists_and_gets_including_tombstone() {
    let p = pool().await;
    books::upsert_books(
        &p,
        &[
            book_row("b1", "夜行", Some("夜鹿"), "pdf", 4096),
            book_row("b2", "黎明", None, "epub", 2048),
        ],
    )
    .await
    .unwrap();
    let mut tomb = book_row("b3", "白页", Some("周迅"), "pdf", 1024);
    tomb.deleted = true;
    books::upsert_books(&p, &[tomb]).await.unwrap();
    let rows = list_items(&p, 10, 0).await.unwrap();
    assert_eq!(rows.len(), 2, "排 deleted");
    assert!(rows.iter().all(|r| r.domain == "book"));
    assert!(rows.iter().all(|r| r.cover_thumb_id.is_none()));
    let single = get_item(&p, "b3").await.unwrap();
    assert!(single.unwrap().deleted, "tombstone 可读（UI 兜底）");
    assert!(get_item(&p, "nope").await.unwrap().is_none());
}

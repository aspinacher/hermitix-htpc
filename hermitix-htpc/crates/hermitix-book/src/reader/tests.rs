#![cfg(test)]
#[allow(unused_imports)]
use super::*;
#[allow(unused_imports)]
use crate::client::{BookClient, BookError};
#[allow(unused_imports)]
use crate::library::{db_err, normalize_format, validate_id};
#[allow(unused_imports)]
use hermitix_net::download::{DownloadPriority, DownloadTask};
#[allow(unused_imports)]
use hermitix_net::Queue;
#[allow(unused_imports)]
use serde::{Deserialize, Serialize};
#[allow(unused_imports)]
use sqlx::SqlitePool;
#[allow(unused_imports)]
use std::collections::HashMap;
#[allow(unused_imports)]
use std::path::PathBuf;
#[allow(unused_imports)]
use std::sync::Mutex;
#[allow(unused_imports)]
use std::time::{SystemTime, UNIX_EPOCH};

#[allow(unused_imports)]
use super::*;
#[allow(unused_imports)]
use crate::db::run_migrations;
#[allow(unused_imports)]
use hermitix_net::UserInfo;

async fn pool() -> SqlitePool {
    let pool = crate::db::connect("sqlite::memory:").await.unwrap();
    run_migrations(&pool).await.unwrap();
    pool
}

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

fn envelope(data: serde_json::Value) -> String {
    serde_json::json!({"code":"ok","message":"","traceId":"t-book","data":data}).to_string()
}

fn err_envelope(code: &str, message: &str) -> String {
    serde_json::json!({"code":code,"message":message,"traceId":"t-book-err"}).to_string()
}

fn sample_link() -> ReadLink {
    ReadLink {
        book_id: "b1".into(),
        format: "epub".into(),
        url: "https://s3.example.com/books/b1.epub?X-Amz-Signature=abc".into(),
        expires_in_seconds: 900,
        expires_at_epoch: 10_000,
    }
}

// ====== presign 直链族 ======

/// read presign JSON 契约回归：GET /api/books/{id}/read → {bookId,format,url,
/// expiresInSeconds}；epoch=取链时刻+TTL；空白 id 本地前置拒不发请求。
#[tokio::test]
async fn read_link_fetches_presign_and_computes_expiry() {
    let mut server = mockito::Server::new_async().await;
    let m = server
        .mock("GET", "/api/books/b1/read")
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(envelope(serde_json::json!({
            "bookId":"b1","format":"epub",
            "url":"https://s3.example.com/books/b1.epub?X-Amz-Signature=abc",
            "expiresInSeconds":900
        })))
        .expect(1)
        .create_async()
        .await;
    let client = logged_client(&server).await;
    let before = now_epoch();
    let link = read_link(&client, "b1").await.unwrap();
    assert_eq!(link.book_id, "b1");
    assert_eq!(link.format, "epub");
    assert_eq!(link.expires_in_seconds, 900, "TTL 900s（T-BOO-02）");
    assert!(link.expires_at_epoch >= before + 900, "epoch=取链时刻+TTL");
    assert!(link.expires_at_epoch <= before + 902);
    m.assert_async().await;

    // 空白 id 前置拒（零 mock：若发请求必不匹配 expect(1)）。
    let server2 = mockito::Server::new_async().await;
    let client2 = logged_client(&server2).await;
    assert!(matches!(
        read_link(&client2, "   ").await,
        Err(BookError::Validation(_))
    ));
}

/// T-BOO-02 余量折减下限：TTL 低于预刷窗口（net PRESIGN_RENEW_LEAD_SECS
/// 300s）判不可用；达到/超过窗口可用（边界含 300s）。服务端 TTL 可配，
/// 客户端禁止按 900s 兜底假设继续。
#[test]
fn link_ttl_unusable_respects_renew_lead() {
    let usable = |ttl: i64| ReadLink {
        book_id: "b1".into(),
        format: "epub".into(),
        url: String::new(),
        expires_in_seconds: ttl,
        expires_at_epoch: 10_000,
    };
    assert!(!link_ttl_unusable(&usable(900)), "缺省 900s 可用");
    assert!(!link_ttl_unusable(&usable(300)), "边界=预刷窗口可用");
    assert!(link_ttl_unusable(&usable(299)), "低于窗口不可用");
    assert!(link_ttl_unusable(&usable(0)), "零 TTL 不可用");
}

/// read 404 → NotFound 透传（书不存在；调用方据此空态提示）。
#[tokio::test]
async fn read_link_not_found_propagates() {
    let mut server = mockito::Server::new_async().await;
    let m = server
        .mock("GET", "/api/books/ghost/read")
        .with_status(404)
        .with_header("content-type", "application/json")
        .with_body(err_envelope("NOT_FOUND", "书不存在: ghost"))
        .expect(1)
        .create_async()
        .await;
    let client = logged_client(&server).await;
    let err = read_link(&client, "ghost").await.expect_err("不存在应上抛");
    assert!(matches!(err, BookError::NotFound(_)), "实际: {err:?}");
    m.assert_async().await;
}

/// TTL 缺省兜底 900s（回包不带 expiresInSeconds 时 PRESIGN_TTL_FALLBACK 兜底）。
#[tokio::test]
async fn read_link_defaults_ttl_when_absent() {
    let mut server = mockito::Server::new_async().await;
    let m = server
        .mock("GET", "/api/books/b2/read")
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(envelope(serde_json::json!({
            "bookId":"b2","format":"pdf",
            "url":"https://s3.example.com/books/b2.pdf?sig=x"
        })))
        .expect(1)
        .create_async()
        .await;
    let client = logged_client(&server).await;
    let link = read_link(&client, "b2").await.unwrap();
    assert_eq!(link.expires_in_seconds, PRESIGN_TTL_FALLBACK_SECS);
    m.assert_async().await;
}

/// renew 决策：300s 预刷窗内 Keep、窗外/过期 Refetch（music player 同款口径）。
#[test]
fn renew_decision_flips_inside_lead_window() {
    let link = sample_link();
    assert!(!link_needs_renew(&link, 9_000));
    assert!(!link_needs_renew(&link, 9_699));
    assert!(link_needs_renew(&link, 9_700));
    assert_eq!(renew_decision(&link, 9_000), RenewDecision::Keep);
    assert_eq!(renew_decision(&link, 9_699), RenewDecision::Keep);
    assert_eq!(renew_decision(&link, 9_700), RenewDecision::Refetch);
    assert_eq!(renew_decision(&link, 12_000), RenewDecision::Refetch);
}

/// 离线阅读任务装配：url/落盘路径/Background 优先级/total 缺省（交引擎推断）。
#[test]
fn offline_read_task_assembles_for_net_engine() {
    let link = sample_link();
    let task = offline_read_task(&link, "cache/downloads/b1.epub");
    assert_eq!(task.url, link.url);
    assert_eq!(task.dest_path, PathBuf::from("cache/downloads/b1.epub"));
    assert_eq!(task.priority, DownloadPriority::Background);
    assert!(task.total_bytes.is_none(), "total 缺省由引擎推断");
}

// ====== 格式守卫族 ======

/// 渲染闭集：pdf/epub（含大小写/空白归一）放行；cbz/txt 拒（以 DDL 为准，
/// 布局稿 CBZ 文字登记待裁）。
#[test]
fn render_format_guard_closed_set() {
    assert!(is_renderable("pdf"));
    assert!(is_renderable("EPUB"));
    assert!(is_renderable(" epub "));
    assert!(!is_renderable("cbz"), "cbz 不在 DDL 闭集（待裁）");
    assert!(!is_renderable("txt"));
    assert_eq!(ensure_renderable("PDF").unwrap(), "pdf");
    assert!(
        matches!(ensure_renderable("cbz"), Err(BookError::Validation(ref m)) if m.contains("不支持的渲染格式")),
        "cbz 拒渲染并提示"
    );
}

// ====== 进度双形态 DTO 族 ======

/// 双形态归一：无记录默认态（position 空串、percent 0）+ 有记录实体
/// （id/userId/updatedAt 带出）+ percent 越界钳 0..=100 + null percent 兜底 0。
#[test]
fn snapshot_from_dto_handles_both_forms() {
    let default_form: ProgressDto = serde_json::from_value(serde_json::json!({
        "bookId":"b1","position":"","percent":0
    }))
    .unwrap();
    assert_eq!(
        snapshot_from_dto(&default_form),
        ProgressSnapshot::default()
    );
    let full: ProgressDto = serde_json::from_value(serde_json::json!({
        "id":"p1","userId":"u1","bookId":"b1","position":"epubcfi(/2/4/10)",
        "percent":42,"updatedAt":"2026-11-29T10:00:00.000Z"
    }))
    .unwrap();
    assert_eq!(full.id.as_deref(), Some("p1"));
    let snap = snapshot_from_dto(&full);
    assert_eq!(snap.position, "epubcfi(/2/4/10)", "不透明串原样");
    assert_eq!(snap.percent, 42);
    let over: ProgressDto = serde_json::from_value(serde_json::json!({
        "bookId":"b1","position":"p9","percent":150
    }))
    .unwrap();
    assert_eq!(snapshot_from_dto(&over).percent, 100, "越界钳制");
    let null_pct: ProgressDto = serde_json::from_value(serde_json::json!({
        "bookId":"b1","position":"p1","percent":null
    }))
    .unwrap();
    assert_eq!(snapshot_from_dto(&null_pct).percent, 0, "null 兜底 0");
}

/// 进度读取：在线 GET → 归一快照 + 投影 store；空白 id 前置拒。
#[tokio::test]
async fn load_progress_online_projects_snapshot() {
    let mut server = mockito::Server::new_async().await;
    let m = server
        .mock("GET", "/api/books/b1/progress")
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(envelope(serde_json::json!({
            "id":"p1","userId":"u1","bookId":"b1","position":"epubcfi(/2/4/10)",
            "percent":42,"updatedAt":"2026-11-29T10:00:00.000Z"
        })))
        .expect(1)
        .create_async()
        .await;
    let client = logged_client(&server).await;
    let store = InMemoryProgressStore::default();
    let snap = load_progress(&client, &store, "b1").await.unwrap();
    assert_eq!(snap.percent, 42);
    assert_eq!(snap.position, "epubcfi(/2/4/10)");
    assert_eq!(store.load("b1"), Some(snap), "在线读即投影");
    m.assert_async().await;
}

/// 进度读取离线兜底：store 有投影 → 照出；store 空 → 零进度默认态
/// （与服务端无记录同形态，不抛错）。
#[tokio::test]
async fn load_progress_offline_falls_back_then_defaults() {
    let server = mockito::Server::new_async().await; // 零 mock：GET 必失败
    let client = logged_client(&server).await;
    let store = InMemoryProgressStore::default();
    store.save("b1", "p42", 55).unwrap();
    let snap = load_progress(&client, &store, "b1").await.unwrap();
    assert_eq!((snap.position.as_str(), snap.percent), ("p42", 55));
    // store 空 + 离线 → 零进度默认（不抛错）。
    let snap2 = load_progress(&client, &store, "b9").await.unwrap();
    assert_eq!(snap2, ProgressSnapshot::default());
}

/// 进度读取登录态失效上抛（401 触发单飞刷新、刷新端点未 mock → 刷新失败 →
/// Internal 规范文案通道；不吞不回落默认态）。
#[tokio::test]
async fn load_progress_session_expired_propagates() {
    let mut server = mockito::Server::new_async().await;
    let m = server
        .mock("GET", "/api/books/b1/progress")
        .with_status(401)
        .with_header("content-type", "application/json")
        .with_body(err_envelope("UNAUTHORIZED", "登录已过期"))
        .expect(1)
        .create_async()
        .await;
    let client = logged_client(&server).await;
    let store = InMemoryProgressStore::default();
    store.save("b1", "p42", 55).unwrap();
    let err = load_progress(&client, &store, "b1")
        .await
        .expect_err("401 应上抛，禁回落本地投影");
    assert!(err.is_session_expired(), "应落登录态失效通道: {err:?}");
    m.assert_async().await;
}

/// 进度保存：PUT {position,percent} → ack {bookId,saved:true} + 投影 store。
#[tokio::test]
async fn save_progress_puts_and_projects() {
    let mut server = mockito::Server::new_async().await;
    let m = server
        .mock("PUT", "/api/books/b1/progress")
        .match_body(mockito::Matcher::PartialJson(serde_json::json!({
            "position":"chap-3","percent":42
        })))
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(envelope(serde_json::json!({"bookId":"b1","saved":true})))
        .expect(1)
        .create_async()
        .await;
    let client = logged_client(&server).await;
    let store = InMemoryProgressStore::default();
    let ack = save_progress(&client, &store, "b1", Some("chap-3"), Some(42))
        .await
        .unwrap();
    assert!(ack.saved);
    assert_eq!(ack.book_id, "b1");
    assert_eq!(
        store.load("b1"),
        Some(ProgressSnapshot {
            position: "chap-3".into(),
            percent: 42
        }),
        "保存成功即投影"
    );
    m.assert_async().await;
}

/// 进度保存可空形态：position 缺省不序列化（skip_serializing_if）→ 体只含
/// percent；store 投影 position 空串兜底。
#[tokio::test]
async fn save_progress_omits_null_position() {
    let mut server = mockito::Server::new_async().await;
    let m = server
        .mock("PUT", "/api/books/b1/progress")
        .match_body(mockito::Matcher::PartialJson(serde_json::json!({
            "percent":7
        })))
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(envelope(serde_json::json!({"bookId":"b1","saved":true})))
        .expect(1)
        .create_async()
        .await;
    let client = logged_client(&server).await;
    let store = InMemoryProgressStore::default();
    let ack = save_progress(&client, &store, "b1", None, Some(7))
        .await
        .unwrap();
    assert!(ack.saved);
    assert_eq!(
        store.load("b1"),
        Some(ProgressSnapshot {
            position: String::new(),
            percent: 7
        }),
        "position 缺省按空串投影"
    );
    m.assert_async().await;
}

/// 越界 percent 上行即钳 0..=100（读写同判据；线值与投影不分叉）。
#[tokio::test]
async fn save_progress_clamps_out_of_range_percent() {
    let mut server = mockito::Server::new_async().await;
    let m = server
        .mock("PUT", "/api/books/b1/progress")
        .match_body(mockito::Matcher::PartialJson(serde_json::json!({
            "percent":100
        })))
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(envelope(serde_json::json!({"bookId":"b1","saved":true})))
        .expect(1)
        .create_async()
        .await;
    let client = logged_client(&server).await;
    let store = InMemoryProgressStore::default();
    save_progress(&client, &store, "b1", None, Some(250))
        .await
        .unwrap();
    assert_eq!(
        store.load("b1").map(|s| s.percent),
        Some(100),
        "投影与线值同为钳后值"
    );
    m.assert_async().await;
}

// ====== 书签/笔记本地累积族 ======

/// UUIDv4 形态：36 字符、version 4 半字节、variant 0b10、两次不同。
#[test]
fn new_bookmark_id_is_rfc4122_v4_shape() {
    let id = new_bookmark_id();
    assert_eq!(id.len(), 36);
    let hex: String = id.chars().filter(|c| *c != '-').collect();
    assert_eq!(hex.len(), 32);
    assert_eq!(&hex[12..13], "4", "version 4");
    assert!(
        matches!(&hex[16..17], "8" | "9" | "a" | "b"),
        "variant 0b10，实际 {id}"
    );
    assert_ne!(new_bookmark_id(), new_bookmark_id(), "序号派生不重复");
}

/// 书签/笔记全链：kind 闭集拒 + 新增（position 不透明串原样）+ 编辑（note
/// 覆写、kind 转换）+ 属主隔离（非属主编辑 NotFound / 删除 0）+ list 双读口
/// + 软删 tombstone（列表排除、幂等）+ 编辑不存在 → NotFound + 空白 book id
/// 前置拒。
#[tokio::test]
async fn bookmark_crud_local_accumulation() {
    let p = pool().await;
    // kind 越界本地先行拒（DB CHECK 同集，本地省一次必败写）。
    assert!(matches!(
        add_bookmark(&p, "u1", "b1", "highlight", None, None, None).await,
        Err(BookError::Validation(ref m)) if m.contains("闭集")
    ));
    // 空白 book id 前置拒。
    assert!(matches!(
        add_bookmark(&p, "u1", "  ", "bookmark", None, None, None).await,
        Err(BookError::Validation(_))
    ));
    // 新增（position 不透明串原样存取，BOO-G03 不解析）。
    let m1 = add_bookmark(
        &p,
        "u1",
        "b1",
        BOOKMARK_KIND_BOOKMARK,
        Some("epubcfi(/2/4/10)"),
        None,
        None,
    )
    .await
    .unwrap();
    assert_eq!(m1.kind, "bookmark");
    assert_eq!(m1.position.as_deref(), Some("epubcfi(/2/4/10)"));
    assert_eq!(m1.id.len(), 36, "客户端 UUIDv4（P6）");
    assert!(is_valid_kind(BOOKMARK_KIND_NOTE) && !is_valid_kind("highlight"));
    // 编辑：kind 转换 + note 正文 + color（本地优先=末次编辑为准）。
    let edited = edit_bookmark(
        &p,
        "u1",
        &m1.id,
        BOOKMARK_KIND_NOTE,
        Some("p20"),
        Some("划线：夜行"),
        Some("#ffcc00"),
    )
    .await
    .unwrap();
    assert_eq!(edited.kind, "note");
    assert_eq!(edited.note.as_deref(), Some("划线：夜行"));
    assert_eq!(edited.color.as_deref(), Some("#ffcc00"));
    assert_eq!(edited.position.as_deref(), Some("p20"));
    // list 双读口（用户隔离）。
    let in_b1 = list_bookmarks_by_book(&p, "b1").await.unwrap();
    assert_eq!(in_b1.len(), 1);
    assert_eq!(in_b1[0].id, m1.id);
    assert_eq!(list_bookmarks_all(&p, "u1").await.unwrap().len(), 1);
    assert!(list_bookmarks_all(&p, "u2").await.unwrap().is_empty());
    // 编辑不存在 → NotFound；**非属主编辑同样 NotFound**（不泄露存在性）。
    assert!(matches!(
        edit_bookmark(&p, "u1", "ghost-id", BOOKMARK_KIND_NOTE, None, None, None).await,
        Err(BookError::NotFound(_))
    ));
    assert!(matches!(
        edit_bookmark(&p, "u2", &m1.id, BOOKMARK_KIND_NOTE, None, None, None).await,
        Err(BookError::NotFound(_))
    ));
    // 非属主删除不得命中（幂等 0，他人行不动）。
    assert_eq!(remove_bookmark(&p, "u2", &m1.id).await.unwrap(), 0);
    // 软删 tombstone：列表排除 + 幂等（get 仍可见，仓储层兜底）。
    assert_eq!(remove_bookmark(&p, "u1", &m1.id).await.unwrap(), 1);
    assert_eq!(
        remove_bookmark(&p, "u1", &m1.id).await.unwrap(),
        0,
        "重复删幂等"
    );
    assert!(list_bookmarks_by_book(&p, "b1").await.unwrap().is_empty());
    // tombstone 行编辑同拒（Ok 但不生效的假象 → NotFound）。
    assert!(matches!(
        edit_bookmark(&p, "u1", &m1.id, BOOKMARK_KIND_NOTE, None, None, None).await,
        Err(BookError::NotFound(_))
    ));
    assert_eq!(crate::db::quick_check(&p).await.unwrap(), "ok");
}

// ====== 排版四旋钮族（BOO-12，05 §368） ======

/// 钳制 + 生效字号叠加 + 大字判据 + JSON 持久化形态（视图态本地保持，无写端点）。
#[test]
fn typography_clamp_large_text_and_json() {
    let d = Typography::default();
    assert_eq!(
        (d.font_size, d.line_height, d.margin, d.theme),
        (16.0, 1.6, 0.1, ReaderTheme::Sepia),
        "缺省与 config.example.toml [book] 同源"
    );
    // 生效字号 = clamp(font_size × font_scale, 12, 32)；默认 16 × 1.0 不算大字。
    assert!(!is_large_text(&d, 1.0), "16px 不算大字");
    assert!(is_large_text(&d, 1.5), "16×1.5=24px 算大字");
    assert!(
        is_large_text(
            &Typography {
                font_size: 18.0,
                ..d
            },
            1.0
        ),
        "18px 即阈值"
    );
    // 钳位：40px→32；极小→12；font_scale 0.9 压低仍守住下界 12。
    assert_eq!(
        effective_font_size(
            &Typography {
                font_size: 40.0,
                ..d
            },
            2.0
        ),
        32.0
    );
    assert_eq!(
        effective_font_size(
            &Typography {
                font_size: 4.0,
                ..d
            },
            0.9
        ),
        12.0
    );
    // font_scale 非正/非有限按 1.0。
    assert_eq!(effective_font_size(&d, 0.0), 16.0);
    assert_eq!(effective_font_size(&d, f32::NAN), 16.0);
    let clamped = normalize_typography(Typography {
        font_size: 99.0,
        line_height: 0.1,
        margin: 9.0,
        theme: ReaderTheme::Dark,
    });
    assert_eq!(clamped.font_size, 32.0, "字号钳 12..32");
    assert_eq!(clamped.line_height, 1.2, "行距钳 1.2..2.0");
    assert_eq!(clamped.margin, 0.25, "边距钳 0..0.25");
    assert_eq!(clamped.theme, ReaderTheme::Dark, "主题原样");
    let nonfinite = normalize_typography(Typography {
        font_size: f32::NAN,
        line_height: f32::INFINITY,
        margin: f32::NAN,
        theme: ReaderTheme::Light,
    });
    assert_eq!(nonfinite.font_size, 16.0, "NaN 回落缺省");
    assert_eq!(nonfinite.line_height, 1.6, "非有限回落缺省");
    assert_eq!(nonfinite.margin, 0.1, "NaN 回落缺省");
    // JSON roundtrip（camelCase + theme 小写枚举；app 层视图态持久化形态）。
    let json = serde_json::to_string(&Typography {
        font_size: 24.0,
        line_height: 1.8,
        margin: 0.12,
        theme: ReaderTheme::Dark,
    })
    .unwrap();
    assert!(json.contains("\"fontSize\":24.0"), "实际 {json}");
    assert!(json.contains("\"theme\":\"dark\""), "实际 {json}");
    let back: Typography = serde_json::from_str(&json).unwrap();
    assert_eq!(back.font_size, 24.0);
    assert_eq!(back.theme, ReaderTheme::Dark);
    // ReaderTheme 解析（config [book].theme 同源枚举）。
    assert_eq!(ReaderTheme::parse("sepia"), Some(ReaderTheme::Sepia));
    assert_eq!(ReaderTheme::parse(" Dark "), Some(ReaderTheme::Dark));
    assert_eq!(ReaderTheme::parse("ocean"), None);
}

// ====== 翻页导航族（BOO-13） ======

/// 翻页 clamp（首页不前翻/末页不后翻/total 未知不钳上界）+ 页码→percent 派生。
#[test]
fn turn_page_clamps_and_page_percent_derives() {
    let first = ReadingPosition {
        book_id: "b1".into(),
        page: 1,
        total_pages: Some(10),
    };
    assert_eq!(turn_page(&first, PageTurn::Prev).page, 1, "首页不前翻");
    assert_eq!(turn_page(&first, PageTurn::Next).page, 2);
    let last = ReadingPosition {
        book_id: "b1".into(),
        page: 10,
        total_pages: Some(10),
    };
    assert_eq!(turn_page(&last, PageTurn::Next).page, 10, "末页不后翻");
    assert_eq!(turn_page(&last, PageTurn::Prev).page, 9);
    let open = ReadingPosition {
        book_id: "b1".into(),
        page: 3,
        total_pages: None,
    };
    assert_eq!(turn_page(&open, PageTurn::Next).page, 4, "总页未知不钳上界");
    assert_eq!(
        page_percent(&ReadingPosition {
            book_id: "b1".into(),
            page: 3,
            total_pages: Some(10)
        }),
        30
    );
    assert_eq!(page_percent(&last), 100, "末页=100%");
    assert_eq!(page_percent(&open), 0, "total 缺失兜底 0");
    // 大页数不溢出（i128 中间计算；i64 直乘会在 debug 下 panic）。
    let huge = ReadingPosition {
        book_id: "b1".into(),
        page: i64::MAX / 2,
        total_pages: Some(i64::MAX / 2),
    };
    assert_eq!(page_percent(&huge), 100);
    assert_eq!(
        page_percent(&ReadingPosition {
            book_id: "b1".into(),
            page: 0,
            total_pages: Some(10)
        }),
        0,
        "page 0 兜底 0"
    );
    assert_eq!(
        page_percent(&ReadingPosition {
            book_id: "b1".into(),
            page: 5,
            total_pages: Some(0)
        }),
        0,
        "total 0 兜底 0（禁除零）"
    );
    // 极端页号饱和：MIN 不前翻回绕、MAX 不溢出（本地态损坏的防御口径）。
    let min_page = ReadingPosition {
        book_id: "b1".into(),
        page: i64::MIN,
        total_pages: None,
    };
    assert_eq!(turn_page(&min_page, PageTurn::Prev).page, 1);
    assert_eq!(turn_page(&min_page, PageTurn::Next).page, i64::MIN + 1);
    let max_page = ReadingPosition {
        book_id: "b1".into(),
        page: i64::MAX,
        total_pages: None,
    };
    assert_eq!(turn_page(&max_page, PageTurn::Next).page, i64::MAX);
}

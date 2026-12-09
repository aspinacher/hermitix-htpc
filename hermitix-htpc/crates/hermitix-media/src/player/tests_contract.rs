#![cfg(test)]

//! 播放端点 HTTP 契约回归（N3：mockito 进程内 server，禁依赖真实服务端）。
//!
//! 覆盖：
//! - `POST /api/media/{id}/play` 正例（Raw 平铺回包解析）+ 反例（404 → 显式 NotFound）；
//! - `POST /api/playback/record` 正例（服务端 upsert → 本地双写）+ 反例（400 → 显式 Validation）。
//!
//! 范式：crates/hermitix-media/src/sync/tests/e2e.rs（mockito `Server::new_async`）。

use crate::client::MediaClient;
use crate::db;
use crate::history::{record_playback, record_playback_or_queue, PlaybackOutcome};
use crate::player::play::{request_play, PlayOptionsBody};

/// 正例：play 端点 200 → 回包按 Raw 平铺解析（04 §4.1 MEDIA-26）。
#[tokio::test]
async fn play_endpoint_returns_parsed_response() {
    let mut server = mockito::Server::new_async().await;
    let m = server
        .mock("POST", "/api/media/m1/play")
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(
            r#"{"url":"https://s3.example.com/bucket/key?X-Amz-Signature=SIG","proxy_url":"/api/media/m1/stream","expires_at":"2026-12-09T12:00:00Z","transcode_available":false,"transcode_profile":null}"#,
        )
        .expect(1)
        .create_async()
        .await;
    let client = MediaClient::connect(server.url().as_str())
        .await
        .expect("client");
    let play = request_play(&client, "m1", &PlayOptionsBody::default())
        .await
        .expect("play 回包应解析成功");
    assert_eq!(play.proxy_url, "/api/media/m1/stream");
    assert_eq!(play.expires_at.as_deref(), Some("2026-12-09T12:00:00Z"));
    assert!(!play.transcode_available);
    m.assert_async().await;
}

/// 反例：play 端点 404 → `MediaError::NotFound`（**显式失败，禁静默**）。
#[tokio::test]
async fn play_endpoint_not_found_is_explicit_error() {
    let mut server = mockito::Server::new_async().await;
    let m = server
        .mock("POST", "/api/media/nope/play")
        .with_status(404)
        .with_header("content-type", "application/json")
        .with_body(r#"{"code":"not_found","message":"媒体不存在"}"#)
        .expect(1)
        .create_async()
        .await;
    let client = MediaClient::connect(server.url().as_str())
        .await
        .expect("client");
    let error = request_play(&client, "nope", &PlayOptionsBody::default())
        .await
        .expect_err("404 必须显式失败");
    assert!(
        matches!(error, crate::client::MediaError::NotFound(_)),
        "404 应映射 NotFound，实得 {error:?}"
    );
    assert!(!error.user_message().is_empty(), "失败文案不得为空");
    m.assert_async().await;
}

/// 正例：record 端点 200 → 服务端 upsert 成功 → 本地双写（watched/last_position 落库）。
#[tokio::test]
async fn record_endpoint_succeeds_and_writes_local_progress() {
    let mut server = mockito::Server::new_async().await;
    let m = server
        .mock("POST", "/api/playback/record")
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(r#"{"status":"ok","media_id":"m1"}"#)
        .expect(1)
        .create_async()
        .await;
    let client = MediaClient::connect(server.url().as_str())
        .await
        .expect("client");
    let pool = db::connect("sqlite::memory:").await.expect("pool");
    db::run_migrations(&pool).await.expect("migrations");
    // 先有本地行（write_local_progress 是 UPDATE，禁对不存在行生效）。
    db::items::refresh_items(
        &pool,
        &[db::items::MediaItemRow {
            id: "m1".into(),
            title: "沙丘 3".into(),
            title_raw: None,
            object_key: None,
            category_id: None,
            library_id: None,
            file_size: None,
            duration: Some(600),
            width: None,
            height: None,
            format: None,
            cover_thumb_id: None,
            watched: false,
            last_position: 0,
            rating: None,
            deleted: false,
        }],
    )
    .await
    .expect("seed");
    let ack = record_playback(&client, &pool, "m1", 90, Some(600))
        .await
        .expect("上报应成功");
    assert_eq!(ack.status, "ok");
    assert_eq!(ack.media_id, "m1");
    // 本地双写：位置落库 + watched 派生（90/600=15% <90% → 未看完）。
    let row = db::items::get_item(&pool, "m1")
        .await
        .expect("read")
        .expect("row");
    assert_eq!(row.last_position, 90);
    assert!(!row.watched, "15% 进度不应标记看完");
    m.assert_async().await;
}

/// ⑯轮（Q-P11）：record 端点**失败** → **本地双写 + 入补报队列**（进度**不丢**）。
#[tokio::test]
async fn record_failure_queues_local_progress_for_replay() {
    let mut server = mockito::Server::new_async().await;
    let m = server
        .mock("POST", "/api/playback/record")
        .with_status(500)
        .with_header("content-type", "application/json")
        .with_body(r#"{"error":"server unavailable"}"#)
        .expect(1)
        .create_async()
        .await;
    let client = MediaClient::connect(server.url().as_str())
        .await
        .expect("client");
    let pool = db::connect("sqlite::memory:").await.expect("pool");
    db::run_migrations(&pool).await.expect("migrations");
    db::items::refresh_items(
        &pool,
        &[db::items::MediaItemRow {
            id: "m1".into(),
            title: "沙丘 3".into(),
            title_raw: None,
            object_key: None,
            category_id: None,
            library_id: None,
            file_size: None,
            duration: Some(600),
            width: None,
            height: None,
            format: None,
            cover_thumb_id: None,
            watched: false,
            last_position: 0,
            rating: None,
            deleted: false,
        }],
    )
    .await
    .expect("seed");
    let outcome = record_playback_or_queue(&client, &pool, "m1", 90, Some(600))
        .await
        .expect("失败应转为本地留存（禁抛 Err 静默丢）");
    assert!(
        matches!(outcome, PlaybackOutcome::QueuedLocally { .. }),
        "服务端失败应本地留存待补报，实得 {outcome:?}"
    );
    // 本地双写已落（进度不丢）。
    let row = db::items::get_item(&pool, "m1")
        .await
        .expect("read")
        .expect("row");
    assert_eq!(row.last_position, 90, "服务端失败时本地仍应记录进度");
    // 入补报队列（独立表）。
    let pending = db::playback_outbox::list_pending_playback(&pool, 10)
        .await
        .expect("list");
    assert_eq!(pending.len(), 1, "应有一条待补报");
    assert_eq!(pending[0].media_id, "m1");
    assert_eq!(pending[0].position_seconds, 90);
    m.assert_async().await;
}

/// ⑯轮（Q-P11）：record 端点**成功** → **不入补报队列**（不产生冗余待补报）。
#[tokio::test]
async fn record_success_does_not_queue_outbox() {
    let mut server = mockito::Server::new_async().await;
    let m = server
        .mock("POST", "/api/playback/record")
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(r#"{"status":"ok","media_id":"m1"}"#)
        .expect(1)
        .create_async()
        .await;
    let client = MediaClient::connect(server.url().as_str())
        .await
        .expect("client");
    let pool = db::connect("sqlite::memory:").await.expect("pool");
    db::run_migrations(&pool).await.expect("migrations");
    db::items::refresh_items(
        &pool,
        &[db::items::MediaItemRow {
            id: "m1".into(),
            title: "沙丘 3".into(),
            title_raw: None,
            object_key: None,
            category_id: None,
            library_id: None,
            file_size: None,
            duration: Some(600),
            width: None,
            height: None,
            format: None,
            cover_thumb_id: None,
            watched: false,
            last_position: 0,
            rating: None,
            deleted: false,
        }],
    )
    .await
    .expect("seed");
    let outcome = record_playback_or_queue(&client, &pool, "m1", 90, Some(600))
        .await
        .expect("上报应成功");
    assert!(
        matches!(outcome, PlaybackOutcome::Reported { .. }),
        "服务端成功应直报，实得 {outcome:?}"
    );
    let pending = db::playback_outbox::list_pending_playback(&pool, 10)
        .await
        .expect("list");
    assert!(pending.is_empty(), "成功上报不应产生待补报行");
    m.assert_async().await;
}

/// ⑯轮（Q-P40）：补报重放**成功** → 待补报行**被删**（进度已到服务端）。
#[tokio::test]
async fn replay_success_deletes_pending_row() {
    let mut server = mockito::Server::new_async().await;
    let m = server
        .mock("POST", "/api/playback/record")
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(r#"{"status":"ok","media_id":"m1"}"#)
        .expect(1)
        .create_async()
        .await;
    let client = MediaClient::connect(server.url().as_str())
        .await
        .expect("client");
    let pool = db::connect("sqlite::memory:").await.expect("pool");
    db::run_migrations(&pool).await.expect("migrations");
    db::playback_outbox::enqueue_playback(&pool, "m1", 90, Some(600), "offline")
        .await
        .expect("enqueue");
    let stats = crate::history::replay_pending_playback(&client, &pool, 20)
        .await
        .expect("replay");
    assert_eq!(stats.scanned, 1);
    assert_eq!(stats.succeeded, 1);
    assert_eq!(stats.failed, 0);
    assert!(
        db::playback_outbox::list_pending_playback(&pool, 10)
            .await
            .expect("list")
            .is_empty(),
        "补报成功后本地待补报行应被删除"
    );
    m.assert_async().await;
}

/// ⑯轮（Q-P40）：补报重放**失败** → 行**保留** + attempts+1；且**失败即止**（只试首条）。
#[tokio::test]
async fn replay_failure_keeps_row_and_stops_batch() {
    let mut server = mockito::Server::new_async().await;
    let m = server
        .mock("POST", "/api/playback/record")
        .with_status(500)
        .with_header("content-type", "application/json")
        .with_body(r#"{"error":"server unavailable"}"#)
        .expect(1)
        .create_async()
        .await;
    let client = MediaClient::connect(server.url().as_str())
        .await
        .expect("client");
    let pool = db::connect("sqlite::memory:").await.expect("pool");
    db::run_migrations(&pool).await.expect("migrations");
    db::playback_outbox::enqueue_playback(&pool, "m1", 90, Some(600), "offline")
        .await
        .expect("enqueue");
    db::playback_outbox::enqueue_playback(&pool, "m2", 120, Some(600), "offline")
        .await
        .expect("enqueue");
    let stats = crate::history::replay_pending_playback(&client, &pool, 20)
        .await
        .expect("replay");
    assert_eq!(stats.failed, 1, "首条失败即止（禁连续超时）");
    assert_eq!(stats.succeeded, 0);
    let pending = db::playback_outbox::list_pending_playback(&pool, 10)
        .await
        .expect("list");
    assert_eq!(pending.len(), 2, "失败后行保留（待下次重试）");
    // 注：两行 updated_at 可能同毫秒 → 排序位置**不稳定** → 按 media_id 定位（禁依赖下标）。
    let m1 = pending
        .iter()
        .find(|row| row.media_id == "m1")
        .expect("m1 行");
    assert_eq!(m1.attempts, 2, "失败 attempts+1");
    m.assert_async().await;
}

/// ⑯轮（Q-P40）：limit ≤ 0 → **不动表**（禁无限取全表）。
#[tokio::test]
async fn replay_non_positive_limit_does_not_touch_table() {
    let server = mockito::Server::new_async().await;
    let client = MediaClient::connect(server.url().as_str())
        .await
        .expect("client");
    let pool = db::connect("sqlite::memory:").await.expect("pool");
    db::run_migrations(&pool).await.expect("migrations");
    db::playback_outbox::enqueue_playback(&pool, "m1", 90, Some(600), "offline")
        .await
        .expect("enqueue");
    let stats = crate::history::replay_pending_playback(&client, &pool, 0)
        .await
        .expect("replay");
    assert_eq!(stats.scanned, 0);
    assert_eq!(
        db::playback_outbox::list_pending_playback(&pool, 10)
            .await
            .expect("list")
            .len(),
        1,
        "limit<=0 不应改动待补报表"
    );
}

/// 反例：record 端点 400 → `MediaError::Validation`（**显式失败，禁静默**）。
#[tokio::test]
async fn record_endpoint_bad_request_is_explicit_error() {
    let mut server = mockito::Server::new_async().await;
    let m = server
        .mock("POST", "/api/playback/record")
        .with_status(400)
        .with_header("content-type", "application/json")
        .with_body(r#"{"code":"bad_request","message":"position_seconds 非法"}"#)
        .expect(1)
        .create_async()
        .await;
    let client = MediaClient::connect(server.url().as_str())
        .await
        .expect("client");
    let pool = db::connect("sqlite::memory:").await.expect("pool");
    db::run_migrations(&pool).await.expect("migrations");
    let error = record_playback(&client, &pool, "m1", -1, Some(600))
        .await
        .expect_err("400 必须显式失败");
    assert!(
        matches!(error, crate::client::MediaError::Validation(_)),
        "400 应映射 Validation，实得 {error:?}"
    );
    m.assert_async().await;
}

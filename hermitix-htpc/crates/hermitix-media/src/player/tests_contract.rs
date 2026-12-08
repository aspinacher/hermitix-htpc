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
use crate::history::record_playback;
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

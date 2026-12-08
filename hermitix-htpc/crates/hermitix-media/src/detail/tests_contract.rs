#![cfg(test)]

//! 媒体详情端点 HTTP 契约回归（mockito 进程内 server，禁依赖真实服务端）。
//!
//! 覆盖：
//! - `GET /api/media/{id}` 正例（Raw 平铺实体解析）+ 反例（404 → 显式 NotFound）；
//! - `GET /api/media/{id}/metadata` 正例（found=true 带实体）+ 反例（found=false → None）。
//!
//! 范式：crates/hermitix-media/src/player/tests_contract.rs（④步 N3 建立的同款范式）。
//! 缘起：原 detail.rs 的 6 条测试**全为纯 DTO 反序列化**（无 HTTP 往返），
//! 端点路径 / Raw 信封 / 错误码映射均无回归保护 → 本文件补齐数据面契约回归
//! （P7 媒体详情页立项前置，见 补篇五 §三~§四）。

use crate::client::MediaClient;
use crate::detail::{get_media, get_metadata};

/// 正例：详情端点 200 → Raw 平铺实体解析（MEDIA-23，契约盘点标「已实证（L1）」）。
#[tokio::test]
async fn media_detail_endpoint_parses_raw_entity() {
    let mut server = mockito::Server::new_async().await;
    let m = server
        .mock("GET", "/api/media/m1")
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(
            r#"{"id":"m1","title":"沙丘 3","title_raw":"dune3.mkv","file_size":123456789,"duration":9360,"format":"mkv","cover_thumb_id":"th1","rating":3}"#,
        )
        .expect(1)
        .create_async()
        .await;
    let client = MediaClient::connect(server.url().as_str())
        .await
        .expect("client");
    let item = get_media(&client, "m1").await.expect("详情应解析成功");
    assert_eq!(item.id, "m1");
    assert_eq!(item.title.as_deref(), Some("沙丘 3"));
    assert_eq!(item.duration, Some(9360));
    assert_eq!(item.format.as_deref(), Some("mkv"));
    assert_eq!(item.rating, Some(3));
    m.assert_async().await;
}

/// 反例：详情端点 404 → `MediaError::NotFound`（**显式失败，禁静默**）。
#[tokio::test]
async fn media_detail_endpoint_not_found_is_explicit_error() {
    let mut server = mockito::Server::new_async().await;
    let m = server
        .mock("GET", "/api/media/nope")
        .with_status(404)
        .with_header("content-type", "application/json")
        .with_body(r#"{"code":"not_found","message":"媒体不存在"}"#)
        .expect(1)
        .create_async()
        .await;
    let client = MediaClient::connect(server.url().as_str())
        .await
        .expect("client");
    let error = get_media(&client, "nope")
        .await
        .expect_err("404 必须显式失败");
    assert!(
        matches!(error, crate::client::MediaError::NotFound(_)),
        "404 应映射 NotFound，实得 {error:?}"
    );
    assert!(!error.user_message().is_empty(), "失败文案不得为空");
    m.assert_async().await;
}

/// 正例：元数据端点 200 且 found=true → 带实体（MEDIA-28 包装 found/metadata）。
#[tokio::test]
async fn metadata_endpoint_found_true_returns_entity() {
    let mut server = mockito::Server::new_async().await;
    let m = server
        .mock("GET", "/api/media/m1/metadata")
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(
            r#"{"found":true,"metadata":{"itemId":"m1","tmdbId":550,"titleCn":"搏击俱乐部","overview":"简介","releaseDate":"1999-10-15","runtime":139}}"#,
        )
        .expect(1)
        .create_async()
        .await;
    let client = MediaClient::connect(server.url().as_str())
        .await
        .expect("client");
    let meta = get_metadata(&client, "m1")
        .await
        .expect("元数据查询应成功")
        .expect("found=true 应带实体");
    assert_eq!(meta.item_id.as_deref(), Some("m1"));
    assert_eq!(meta.title_cn.as_deref(), Some("搏击俱乐部"));
    assert_eq!(meta.runtime, Some(139));
    m.assert_async().await;
}

/// 反例：元数据端点 found=false → `None`（**禁造实体**；MEDIA-28 契约：metadata=null）。
#[tokio::test]
async fn metadata_endpoint_found_false_returns_none() {
    let mut server = mockito::Server::new_async().await;
    let m = server
        .mock("GET", "/api/media/m2/metadata")
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(r#"{"found":false,"metadata":null}"#)
        .expect(1)
        .create_async()
        .await;
    let client = MediaClient::connect(server.url().as_str())
        .await
        .expect("client");
    let meta = get_metadata(&client, "m2").await.expect("元数据查询应成功");
    assert!(meta.is_none(), "found=false 时禁造实体（应返 None）");
    m.assert_async().await;
}

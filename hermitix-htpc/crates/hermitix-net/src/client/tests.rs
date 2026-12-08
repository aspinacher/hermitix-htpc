#![cfg(test)]
#[allow(unused_imports)]
use super::*;
#[allow(unused_imports)]
use crate::error::{classify_code, classify_status, parse_retry_after, with_context, NetError};
#[allow(unused_imports)]
use crate::limiter::{DomainLimiter, Queue};
#[allow(unused_imports)]
use crate::token_store::TokenStore;
#[allow(unused_imports)]
use reqwest::{Method, Response};
#[allow(unused_imports)]
use serde_json::Value;
#[allow(unused_imports)]
use std::path::PathBuf;
#[allow(unused_imports)]
use std::sync::Arc;
#[allow(unused_imports)]
use std::time::{Duration, Instant};
#[allow(unused_imports)]
use tokio::sync::Mutex;
#[allow(unused_imports)]
use url::Url;

#[allow(unused_imports)]
use super::*;

#[test]
fn envelope_routing_by_domain() {
    assert_eq!(envelope_for_path("/api/media/items"), Envelope::Raw);
    assert_eq!(envelope_for_path("/api/discover"), Envelope::Raw);
    assert_eq!(envelope_for_path("/api/auth/login"), Envelope::Host);
    assert_eq!(envelope_for_path("/api/vision/photos"), Envelope::Host);
    assert_eq!(envelope_for_path("/api/lobby/games"), Envelope::Host);
}

/// media 域 playback 端点组同属 media 域 → Raw 平铺（基线快照 MEDIA-41 实测
/// `response_form=Raw` / `live_response_form=Raw`）。原实现漏判前缀 → Raw 回包被
/// 当 Host 解析 → 200 误报 Internal（2026-12-09 N3 契约回归实证）。
#[test]
fn envelope_routing_covers_media_playback_group() {
    assert_eq!(
        envelope_for_path("/api/playback/record"),
        Envelope::Raw,
        "播放心跳端点实测为 Raw 平铺（MEDIA-41）"
    );
    assert_eq!(
        envelope_for_path("/api/playback/history"),
        Envelope::Raw,
        "观看历史端点实测为 Raw 平铺（MEDIA-42）"
    );
}

#[test]
fn host_success_takes_data() {
    let body = br#"{"code":"ok","message":"","traceId":"t1","data":{"page":1,"items":[]}}"#;
    let v = parse_host_envelope(200, body, None).unwrap();
    assert_eq!(v["page"], 1);
}

#[test]
fn host_failure_maps_code() {
    let body = br#"{"code":"FORBIDDEN","message":"denied","data":null,"traceId":"t2"}"#;
    let e = parse_host_envelope(403, body, None).unwrap_err();
    assert_eq!(e, NetError::Forbidden);
}

#[test]
fn host_unauthorized_dual_path() {
    // HTTP 200 但 code=UNAUTHORIZED（vision 路径）也判 401。
    let body = br#"{"code":"UNAUTHORIZED","message":"expired","traceId":"t3"}"#;
    let e = parse_host_envelope(200, body, None).unwrap_err();
    assert_eq!(e, NetError::Unauthorized);
    let e2 = parse_host_envelope(401, body, None).unwrap_err();
    assert_eq!(e2, NetError::Unauthorized);
}

#[test]
fn raw_success_flat_and_failure_mapped() {
    let ok = br#"{"page":1,"size":50,"total":2,"items":[{"id":"m_1"}]}"#;
    let v = parse_raw_envelope(200, ok, None).unwrap();
    assert_eq!(v["items"][0]["id"], "m_1");
    let bad = br#"{"code":"not_found","message":"media not found"}"#;
    let e = parse_raw_envelope(404, bad, None).unwrap_err();
    assert_eq!(e, NetError::NotFound);
    let e401 = parse_raw_envelope(401, b"{}", None).unwrap_err();
    assert_eq!(e401, NetError::Unauthorized);
}

#[test]
fn rate_limited_reads_retry_after() {
    let body = br#"{"code":"RATE_LIMITED","message":"slow down","traceId":"t4"}"#;
    let e = parse_host_envelope(429, body, Some(9)).unwrap_err();
    assert_eq!(
        e,
        NetError::RateLimited {
            retry_after: Some(9)
        }
    );
}

#[test]
fn non_json_falls_back_to_status() {
    let e = parse_host_envelope(502, b"<html>bad gateway</html>", None).unwrap_err();
    assert_eq!(e, NetError::External);
}

#[test]
fn trace_id_extracted() {
    let body = br#"{"code":"INTERNAL","message":"boom","traceId":"t_9f2c"}"#;
    assert_eq!(extract_trace_id(body).as_deref(), Some("t_9f2c"));
    assert_eq!(extract_trace_id(b"not json"), None);
}

#[test]
fn raw_body_builder_and_query_pairs() {
    let opts = RequestOpts::new(Method::POST, "/api/media/upload", Queue::Background)
        .query("object_key", "media/space in name.mp4")
        .query("title", " Wonders ")
        .raw_body(vec![1u8, 2, 3], "application/octet-stream");
    assert_eq!(opts.query.len(), 2);
    assert_eq!(opts.query[0].0, "object_key");
    assert_eq!(opts.query[0].1, "media/space in name.mp4");
    let raw = opts.raw_body.as_ref().expect("raw body 应已设置");
    match raw {
        RawBody::Bytes {
            bytes,
            content_type,
        } => {
            assert_eq!(bytes, &vec![1u8, 2, 3]);
            assert_eq!(content_type, "application/octet-stream");
        }
        RawBody::File { .. } => panic!("raw_body builder 应产 Bytes 变体"),
    }
    assert!(opts.raw_progress.is_none(), "Bytes 体不配进度槽");
    // 与 JSON body 互斥由 send_once 分支序保证（raw 优先）；builder 层不拦截同置。
    let both = RequestOpts::new(Method::POST, "/api/media/upload", Queue::Background)
        .body(serde_json::json!({"unused": true}))
        .raw_body(vec![9], "text/plain");
    assert!(both.raw_body.is_some() && both.body.is_some());
}

/// P1-2 builder 形态：raw_file 产 File 变体 + raw_progress 独立挂槽；
/// 文件路径/类型与回调槽解耦（Bytes 体无槽也合法）。
#[test]
fn raw_file_builder_and_progress_slot_shape() {
    let opts = RequestOpts::new(Method::POST, "/api/vision/upload", Queue::Background)
        .query("filename", "holiday.jpg")
        .raw_file("D:/photos/holiday.jpg", "application/octet-stream")
        .raw_progress(|_done: u64, _total: u64| {});
    assert_eq!(opts.query.len(), 1);
    match opts.raw_body.as_ref().expect("raw body 应已设置") {
        RawBody::Bytes { .. } => panic!("raw_file builder 应产 File 变体"),
        RawBody::File { path, content_type } => {
            assert_eq!(path, &PathBuf::from("D:/photos/holiday.jpg"));
            assert_eq!(content_type, "application/octet-stream");
        }
    }
    assert!(opts.raw_progress.is_some(), "File 体可配进度槽");
    // Clone 安全（RequestOpts 整体克隆：Arc 槽共享，401 重试复用同一回调）。
    let cloned = opts.clone();
    assert!(cloned.raw_body.is_some() && cloned.raw_progress.is_some());
}

#[tokio::test]
async fn build_url_appends_query_and_query_token() {
    // base.join(path) + query 编码 + QueryToken 尾部 token=（上传/直链双口径）。
    let tokens = Arc::new(TokenStore::new());
    tokens.apply("jwt-3".into(), None, 1800, None).await;
    let limiter = Arc::new(DomainLimiter::new());
    let client = ApiClient::new(
        "http://127.0.0.1:9".parse().expect("url"),
        Arc::clone(&tokens),
        limiter,
    );
    let opts = RequestOpts::new(Method::POST, "/api/media/upload", Queue::Background)
        .query("object_key", "media/a b.mp4")
        .query("content_type", "video/mp4")
        .auth(AuthMode::QueryToken);
    let url = client.build_url(&opts).await.expect("build_url");
    let pairs: Vec<(String, String)> = url
        .query_pairs()
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();
    assert!(pairs.contains(&("object_key".into(), "media/a b.mp4".into())));
    assert!(pairs.contains(&("content_type".into(), "video/mp4".into())));
    assert!(pairs.contains(&("token".into(), "jwt-3".into())));
    assert_eq!(url.path(), "/api/media/upload");
}

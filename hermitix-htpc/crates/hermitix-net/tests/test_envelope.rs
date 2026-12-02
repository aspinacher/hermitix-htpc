//! test_envelope：双信封解析 + 错误码映射 + 401 单飞刷新的 mockito 进程内契约回归
//! （M1 出口命名测试；04 §1.2 ④/§2.1/§2.2/§2.3/§6.2；07 §7 口径：mockito 进程内
//! 本地 server，**不存在「服务端不可达」判定分支**，禁 ignore/early-return skip）。
//!
//! 用例矩阵（Host 六 + Raw 三 + 单飞三）：
//! - Host 成功 login：`code=="ok"` → data.tokenPayload（access/refresh/expires_in/user）
//! - Host 失败 403 FORBIDDEN、404 NOT_FOUND、422 VALIDATION（message 透传）
//! - Host 双路 401：HTTP 401 与 200+code==UNAUTHORIZED 均判 Unauthorized
//! - Raw 成功平铺（media 列表 page/size/total/items 顶层直出）
//! - Raw 失败小写下划线 not_found / conflict；Raw 401 按 HTTP 状态判
//! - 429 + Retry-After 头 → RateLimited{retry_after:Some(秒)}
//! - 401 单飞：Raw 401 → Auth 队列 refresh → 原请求重试一次成功（同令牌快照变更可见）
//! - 401 单飞（Host 语义）：200+UNAUTHORIZED → refresh → 重试成功
//! - 单飞刷新失败：refresh 401 → 清 access/refresh 保留 remember + RefreshFailed
//! - 媒体上传链路：POST /api/media/upload query 传参 + raw octet-stream body
//!   （201 Raw 平铺回实体；body 与 query 逐项 mockito 匹配）
//! - presign 直传 PUT：2xx=Ok（无令牌也传，签名自带权限）/ 403=Forbidden
//! - DELETE 204 无体（Raw 路径）：空 2xx 体 → Value::Null（G1 修复回归：
//!   media DELETE /api/media/{id} 与 categories 204 均走此路径，不再误判 Decode）

use std::sync::Arc;

use hermitix_net::{
    ApiClient, AuthMode, DomainLimiter, NetError, Queue, RequestOpts, TokenSnapshot, TokenStore,
    UserInfo,
};
use reqwest::Method;
use serde_json::{json, Value};

async fn make_client(base: &str, tokens: Arc<TokenStore>) -> ApiClient {
    ApiClient::new(
        base.parse().expect("base url"),
        tokens,
        Arc::new(DomainLimiter::new()),
    )
}

fn opts(path: &str, queue: Queue) -> RequestOpts {
    RequestOpts::new(Method::GET, path, queue)
}

// ---------- Host 信封 ----------

#[tokio::test]
async fn host_login_success_takes_data_payload() {
    let mut server = mockito::Server::new_async().await;
    let m = server
        .mock("POST", "/api/auth/login")
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(
            r#"{"code":"ok","message":"","traceId":"t_login",
                "data":{"access":"jwt-1","refresh":"r-1","expires_in":1800,
                        "token_type":"Bearer",
                        "user":{"userId":"u_1","username":"dad","status":"active","roles":["admin"]}}}"#,
        )
        .create_async()
        .await;

    let tokens = Arc::new(TokenStore::new());
    let client = make_client(&server.url(), Arc::clone(&tokens)).await;
    let data = client
        .request(
            RequestOpts::new(Method::POST, "/api/auth/login", Queue::Auth)
                .auth(AuthMode::None)
                .body(json!({"username":"dad","password":"pw","device":"客厅-PC"})),
        )
        .await
        .expect("login 应成功");
    assert_eq!(data["access"], "jwt-1");
    assert_eq!(data["user"]["roles"][0], "admin");
    m.assert_async().await;
}

#[tokio::test]
async fn host_failures_map_error_codes() {
    let mut server = mockito::Server::new_async().await;
    let forbidden = server
        .mock("GET", "/api/vision/photos")
        .with_status(403)
        .with_header("content-type", "application/json")
        .with_body(r#"{"code":"FORBIDDEN","message":"权限不足","data":null,"traceId":"t_f"}"#)
        .create_async()
        .await;
    let not_found = server
        .mock("GET", "/api/lobby/games/missing")
        .with_status(404)
        .with_header("content-type", "application/json")
        .with_body(r#"{"code":"NOT_FOUND","message":"not found","traceId":"t_n"}"#)
        .create_async()
        .await;

    let tokens = Arc::new(TokenStore::new());
    tokens
        .apply("jwt".into(), Some("r".into()), 1800, None)
        .await;
    let client = make_client(&server.url(), Arc::clone(&tokens)).await;

    let e = client
        .request(opts("/api/vision/photos", Queue::Interactive))
        .await
        .unwrap_err();
    assert_eq!(e, NetError::Forbidden);
    let e2 = client
        .request(opts("/api/lobby/games/missing", Queue::Interactive))
        .await
        .unwrap_err();
    assert_eq!(e2, NetError::NotFound);
    forbidden.assert_async().await;
    not_found.assert_async().await;
}

#[tokio::test]
async fn host_validation_message_passes_through() {
    let mut server = mockito::Server::new_async().await;
    server
        .mock("PUT", "/api/lobby/games/1")
        .with_status(422)
        .with_header("content-type", "application/json")
        .with_body(r#"{"code":"VALIDATION","message":"标题不能为空","traceId":"t_v"}"#)
        .create_async()
        .await;
    let tokens = Arc::new(TokenStore::new());
    tokens
        .apply("jwt".into(), Some("r".into()), 1800, None)
        .await;
    let client = make_client(&server.url(), tokens).await;
    let e = client
        .request(
            RequestOpts::new(Method::PUT, "/api/lobby/games/1", Queue::Interactive).body(json!({})),
        )
        .await
        .unwrap_err();
    match e {
        NetError::Validation(m) => assert!(m.contains("标题不能为空")),
        other => panic!("期望 Validation，实际 {other:?}"),
    }
}

// ---------- Raw 平铺 ----------

#[tokio::test]
async fn raw_media_list_is_flat() {
    let mut server = mockito::Server::new_async().await;
    server
        .mock("GET", "/api/media/items")
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(r#"{"page":1,"size":50,"total":1234,"items":[{"id":"m_1","title":"Wonders","type":"movie"}]}"#)
        .create_async()
        .await;
    let tokens = Arc::new(TokenStore::new());
    tokens
        .apply("jwt".into(), Some("r".into()), 1800, None)
        .await;
    let client = make_client(&server.url(), tokens).await;
    let data = client
        .request(opts("/api/media/items", Queue::Interactive))
        .await
        .expect("Raw 列表应平铺直出");
    assert_eq!(data["total"], 1234);
    assert_eq!(data["items"][0]["id"], "m_1");
}

#[tokio::test]
async fn raw_failures_lowercase_codes() {
    let mut server = mockito::Server::new_async().await;
    let nf = server
        .mock("GET", "/api/media/items/missing")
        .with_status(404)
        .with_header("content-type", "application/json")
        .with_body(r#"{"code":"not_found","message":"media not found"}"#)
        .create_async()
        .await;
    let conflict = server
        .mock("POST", "/api/media")
        .with_status(409)
        .with_header("content-type", "application/json")
        .with_body(r#"{"code":"conflict","message":"duplicate title"}"#)
        .create_async()
        .await;
    let tokens = Arc::new(TokenStore::new());
    tokens
        .apply("jwt".into(), Some("r".into()), 1800, None)
        .await;
    let client = make_client(&server.url(), tokens).await;
    assert_eq!(
        client
            .request(opts("/api/media/items/missing", Queue::Interactive))
            .await
            .unwrap_err(),
        NetError::NotFound
    );
    assert_eq!(
        client
            .request(
                RequestOpts::new(Method::POST, "/api/media", Queue::Interactive).body(json!({}))
            )
            .await
            .unwrap_err(),
        NetError::Conflict
    );
    nf.assert_async().await;
    conflict.assert_async().await;
}

// ---------- 429 / 410 ----------

#[tokio::test]
async fn rate_limited_reads_retry_after_header() {
    let mut server = mockito::Server::new_async().await;
    let m = server
        .mock("POST", "/api/auth/pair")
        .with_status(429)
        .with_header("content-type", "application/json")
        .with_header("Retry-After", "12")
        .with_body(r#"{"code":"RATE_LIMITED","message":"too many","traceId":"t_r"}"#)
        .create_async()
        .await;
    let tokens = Arc::new(TokenStore::new());
    let client = make_client(&server.url(), tokens).await;
    let e = client
        .request(
            RequestOpts::new(Method::POST, "/api/auth/pair", Queue::Auth)
                .auth(AuthMode::None)
                .body(json!({})),
        )
        .await
        .unwrap_err();
    assert_eq!(
        e,
        NetError::RateLimited {
            retry_after: Some(12)
        }
    );
    m.assert_async().await;
}

// ---------- 401 单飞（Raw 与 Host 双路径） ----------

#[tokio::test]
async fn raw_401_triggers_single_flight_refresh_then_retry() {
    let mut server = mockito::Server::new_async().await;
    // 首次 401（Raw 按 HTTP 状态判）
    let first = server
        .mock("GET", "/api/media/items")
        .with_status(401)
        .with_header("content-type", "application/json")
        .with_body(r#"{"code":"unauthorized","message":"expired"}"#)
        .expect(1)
        .create_async()
        .await;
    // Auth 队列刷新（轮换式）
    let refresh = server
        .mock("POST", "/api/auth/refresh")
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(r#"{"code":"ok","traceId":"t_ref","data":{"access":"jwt-2","refresh":"r-2","expires_in":1800}}"#)
        .expect(1)
        .create_async()
        .await;
    // 重试一次成功
    let retry = server
        .mock("GET", "/api/media/items")
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(r#"{"page":1,"size":50,"total":3,"items":[]}"#)
        .expect(1)
        .create_async()
        .await;

    let tokens = Arc::new(TokenStore::new());
    tokens
        .apply("jwt-1".into(), Some("r-1".into()), 1800, None)
        .await;
    let client = make_client(&server.url(), Arc::clone(&tokens)).await;

    let data = client
        .request(opts("/api/media/items", Queue::Interactive))
        .await
        .expect("单飞刷新后重试应成功");
    assert_eq!(data["total"], 3);
    // 令牌已轮换
    let snap = tokens.snapshot().await;
    assert_eq!(snap.access.as_deref(), Some("jwt-2"));
    assert_eq!(snap.refresh.as_deref(), Some("r-2"));
    first.assert_async().await;
    refresh.assert_async().await;
    retry.assert_async().await;
}

#[tokio::test]
async fn host_code_unauthorized_triggers_single_flight_refresh() {
    let mut server = mockito::Server::new_async().await;
    // HTTP 200 但 code=UNAUTHORIZED（vision 旧路径口径，§2.3 双路识别）
    let first = server
        .mock("GET", "/api/vision/photos")
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(r#"{"code":"UNAUTHORIZED","message":"expired","traceId":"t_u"}"#)
        .expect(1)
        .create_async()
        .await;
    server
        .mock("POST", "/api/auth/refresh")
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(r#"{"code":"ok","data":{"access":"jwt-9","refresh":"r-9","expires_in":1800},"traceId":"t_r2"}"#)
        .expect(1)
        .create_async()
        .await;
    let retry = server
        .mock("GET", "/api/vision/photos")
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(r#"{"code":"ok","data":{"items":[],"total":0},"traceId":"t_ok"}"#)
        .expect(1)
        .create_async()
        .await;

    let tokens = Arc::new(TokenStore::new());
    tokens
        .apply("jwt-8".into(), Some("r-8".into()), 1800, None)
        .await;
    let client = make_client(&server.url(), tokens).await;

    let data = client
        .request(opts("/api/vision/photos", Queue::Interactive))
        .await
        .expect("Host code 401 也应单飞后重试成功");
    assert_eq!(data["total"], 0);
    first.assert_async().await;
    retry.assert_async().await;
}

#[tokio::test]
async fn refresh_failure_clears_session_keeps_remember() {
    let mut server = mockito::Server::new_async().await;
    server
        .mock("GET", "/api/lobby/games")
        .with_status(401)
        .with_header("content-type", "application/json")
        .with_body(r#"{"code":"UNAUTHORIZED","message":"expired","traceId":"t_401"}"#)
        .expect(1)
        .create_async()
        .await;
    server
        .mock("POST", "/api/auth/refresh")
        .with_status(401)
        .with_header("content-type", "application/json")
        .with_body(r#"{"code":"UNAUTHORIZED","message":"refresh rotated","traceId":"t_402"}"#)
        .expect(1)
        .create_async()
        .await;

    let tokens = Arc::new(TokenStore::new());
    tokens
        .apply("jwt-1".into(), Some("r-1".into()), 1800, None)
        .await;
    tokens.set_remember(Some("sel:val".into())).await;
    let client = make_client(&server.url(), Arc::clone(&tokens)).await;

    let e = client
        .request(opts("/api/lobby/games", Queue::Interactive))
        .await
        .unwrap_err();
    assert_eq!(e, NetError::RefreshFailed);
    let snap: TokenSnapshot = tokens.snapshot().await;
    assert!(snap.access.is_none() && snap.refresh.is_none());
    assert_eq!(snap.remember.as_deref(), Some("sel:val"));
}

// ---------- 401 单飞双重检查 ----------

#[tokio::test]
async fn concurrent_401s_trigger_exactly_one_refresh() {
    let mut server = mockito::Server::new_async().await;
    // 两个并发请求均先 401
    let first = server
        .mock("GET", "/api/media/items")
        .with_status(401)
        .with_header("content-type", "application/json")
        .with_body(r#"{"code":"unauthorized","message":"expired"}"#)
        .expect(2)
        .create_async()
        .await;
    // 单飞：refresh 只允许一次（若退化为并行刷新，本 mock 命中 2 次即 FAIL）
    let refresh = server
        .mock("POST", "/api/auth/refresh")
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(r#"{"code":"ok","data":{"access":"jwt-2","refresh":"r-2","expires_in":1800},"traceId":"t_r"}"#)
        .expect(1)
        .create_async()
        .await;
    let retry = server
        .mock("GET", "/api/media/items")
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(r#"{"page":2,"size":50,"total":7,"items":[]}"#)
        .expect(2)
        .create_async()
        .await;

    let tokens = Arc::new(TokenStore::new());
    tokens
        .apply("jwt-1".into(), Some("r-1".into()), 1800, None)
        .await;
    let client = Arc::new(make_client(&server.url(), Arc::clone(&tokens)).await);

    let (a, b) = tokio::join!(
        client.request(opts("/api/media/items", Queue::Interactive)),
        client.request(opts("/api/media/items", Queue::Interactive)),
    );
    assert!(
        a.is_ok() && b.is_ok(),
        "两并发请求均应重试成功: {a:?} / {b:?}"
    );
    let snap = tokens.snapshot().await;
    assert_eq!(
        snap.access.as_deref(),
        Some("jwt-2"),
        "refresh 恰一次并轮换"
    );
    first.assert_async().await;
    refresh.assert_async().await;
    retry.assert_async().await;
}

// ---------- 用户体回填（/api/auth/me 语义） ----------

#[tokio::test]
async fn user_info_serde_matches_camelcase_payload() {
    let user: UserInfo = serde_json::from_str(
        r#"{"userId":"u_7","username":"kid","email":null,"status":"active","roles":["kid"]}"#,
    )
    .expect("UserInfo camelCase 反序列化");
    assert_eq!(user.user_id, "u_7");
    assert_eq!(user.roles, vec!["kid".to_string()]);
    let value: Value = serde_json::to_value(&user).unwrap();
    assert_eq!(value["userId"], "u_7");
}

// ---------- 上传链路（raw body + query 传参 + presign 直传 PUT） ----------

#[tokio::test]
async fn media_upload_sends_query_and_octet_stream() {
    let mut server = mockito::Server::new_async().await;
    let m = server
        .mock("POST", "/api/media/upload")
        .match_query(mockito::Matcher::AllOf(vec![
            mockito::Matcher::UrlEncoded("object_key".into(), "media/m_9.mp4".into()),
            mockito::Matcher::UrlEncoded("title".into(), "Wonders".into()),
            mockito::Matcher::UrlEncoded("content_type".into(), "video/mp4".into()),
        ]))
        .match_header("content-type", "application/octet-stream")
        .match_body(b"\x00\x01BINARY-MKV".to_vec())
        .with_status(201)
        .with_header("content-type", "application/json")
        .with_body(r#"{"id":"m_9","title":"Wonders","type":"movie","fileSize":1048576}"#)
        .create_async()
        .await;

    let tokens = Arc::new(TokenStore::new());
    tokens
        .apply("jwt".into(), Some("r".into()), 1800, None)
        .await;
    let client = make_client(&server.url(), tokens).await;
    let data = client
        .request(
            RequestOpts::new(Method::POST, "/api/media/upload", Queue::Background)
                .query("object_key", "media/m_9.mp4")
                .query("title", "Wonders")
                .query("content_type", "video/mp4")
                .raw_body(b"\x00\x01BINARY-MKV".to_vec(), "application/octet-stream"),
        )
        .await
        .expect("上传应成功并平铺回实体");
    assert_eq!(data["id"], "m_9");
    assert_eq!(data["type"], "movie");
    m.assert_async().await;
}

/// P1-2 流式文件体：raw_file 路径分块流转发（禁整读堆），mockito 收完整字节 +
/// content-type 头；raw_progress 按已送字节/总字节逐帧上报（末帧=读完，单调不减，
/// 64KB 分块 ≈ 200KB 至少 4 帧）。峰值堆 = 单块 64KB（200KB 文件不进堆）。
#[tokio::test]
async fn file_raw_body_streams_chunks_and_reports_progress() {
    let dir = tempfile::tempdir_in(hermitix_core::tmp::dir()).expect("tempdir");
    let file = dir.path().join("big.bin");
    // 200KB 跨 4 个 64KB 分块（末块 4096 不齐），非零内容可查串帧。
    let payload = vec![7u8; 200_000];
    std::fs::write(&file, &payload).expect("写测试文件");
    let mut server = mockito::Server::new_async().await;
    let m = server
        .mock("POST", "/api/vision/upload")
        .match_query(mockito::Matcher::Any)
        .match_header("content-type", "application/octet-stream")
        .match_body(payload.clone())
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(r#"{"code":"ok","message":"","traceId":"t_s","data":{"id":"p_s"}}"#)
        .create_async()
        .await;

    let frames = Arc::new(std::sync::Mutex::new(Vec::new()));
    let sink = Arc::clone(&frames);
    let tokens = Arc::new(TokenStore::new());
    let client = make_client(&server.url(), tokens).await;
    let data = client
        .request(
            RequestOpts::new(Method::POST, "/api/vision/upload", Queue::Background)
                .query("filename", "big.bin")
                .raw_file(&file, "application/octet-stream")
                .raw_progress(move |done: u64, total: u64| {
                    sink.lock().unwrap().push((done, total));
                }),
        )
        .await
        .expect("流式文件上传应成功并解析信封");
    assert_eq!(data["id"], "p_s");
    m.assert_async().await;

    let frames = frames.lock().unwrap();
    assert_eq!(frames.len(), 4, "200KB/64KB = 4 帧（末帧 4096 不齐）");
    assert_eq!(
        frames.last().copied(),
        Some((200_000, 200_000)),
        "末帧=读完，总字节取自 metadata"
    );
    assert!(
        frames.windows(2).all(|w| w[0].0 <= w[1].0),
        "进度帧单调不减: {frames:?}"
    );
}

/// P1-2 红链对：流式体打开失败（文件不存在）= 本地文件不可读 →
/// Validation（不可重试，同旧 read 失败的本地失败语义；§9 文案不带路径）。
#[tokio::test]
async fn file_raw_body_unreadable_maps_validation() {
    let tokens = Arc::new(TokenStore::new());
    let client = make_client("http://127.0.0.1:9", tokens).await;
    let e = client
        .request(
            RequestOpts::new(Method::POST, "/api/vision/upload", Queue::Background).raw_file(
                "Z:/definitely-not-exist/ghost.jpg",
                "application/octet-stream",
            ),
        )
        .await
        .expect_err("不存在的文件应失败");
    match e {
        NetError::Validation(msg) => {
            assert!(msg.contains("本地文件不可读"), "语义文案: {msg}");
            assert!(!msg.contains("ghost.jpg"), "§9：文案不带路径: {msg}");
        }
        other => panic!("应落 Validation，实为 {other:?}"),
    }
}

#[tokio::test]
async fn presign_put_success_and_forbidden() {
    let mut server = mockito::Server::new_async().await;
    let ok = server
        .mock("PUT", "/presigned/put/m_9")
        .match_query(mockito::Matcher::Any)
        .match_header("content-type", "video/mp4")
        .match_body(b"\x00\x01BINARY-MKV".to_vec())
        .with_status(200)
        .create_async()
        .await;
    let denied = server
        .mock("PUT", "/presigned/put/expired")
        .match_query(mockito::Matcher::Any)
        .with_status(403)
        .with_body("<Error>Request has expired</Error>")
        .create_async()
        .await;

    // 令牌为空：presign URL 自带权限，不经鉴权注入（net 出口设计验证）。
    let tokens = Arc::new(TokenStore::new());
    let client = make_client(&server.url(), tokens).await;

    client
        .put_presigned(
            &format!("{}/presigned/put/m_9?sig=abc", server.url()),
            b"\x00\x01BINARY-MKV".to_vec(),
            "video/mp4",
        )
        .await
        .expect("presign PUT 2xx 应 Ok");
    let e = client
        .put_presigned(
            &format!("{}/presigned/put/expired?sig=old", server.url()),
            Vec::new(),
            "video/mp4",
        )
        .await
        .unwrap_err();
    assert_eq!(e, NetError::Forbidden);
    ok.assert_async().await;
    denied.assert_async().await;
}

// ---------- DELETE 204 无体（G1 修复回归） ----------

#[tokio::test]
async fn media_delete_204_empty_body_resolves_null() {
    let mut server = mockito::Server::new_async().await;
    // Raw 路径（/api/media*）：DELETE 成功 204 无响应体（categories 同款 204）。
    let m = server
        .mock("DELETE", "/api/media/m1")
        .with_status(204)
        .expect(1)
        .create_async()
        .await;

    let tokens = Arc::new(TokenStore::new());
    let client = make_client(&server.url(), Arc::clone(&tokens)).await;
    let data = client
        .request(RequestOpts::new(
            Method::DELETE,
            "/api/media/m1",
            Queue::Interactive,
        ))
        .await
        .expect("204 无体是成功语义，不应报 Decode");
    assert!(data.is_null(), "空 2xx 体 → Value::Null（G1 修复）");
    m.assert_async().await;

    // 回归护栏：非空 2xx 仍按 JSON 解析（修复不许把有体响应吞成 Null）。
    let ok = server
        .mock("GET", "/api/media/m2")
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(r#"{"id":"m2","titleRaw":"有体"}"#)
        .create_async()
        .await;
    let data = client
        .request(opts("/api/media/m2", Queue::Interactive))
        .await
        .expect("有体 2xx 仍走 JSON");
    assert_eq!(data["id"], "m2");
    ok.assert_async().await;
}

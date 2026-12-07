#![cfg(test)]
use super::core::*;
use super::error::*;
use super::opts::*;
use hermitix_net::NetError;
use hermitix_net::{Queue, TokenStore};
use std::sync::Arc;

// 仅测试断言之用（默认 auth 形态断言）：生产构建不经此路径。
use hermitix_net::AuthMode;
use hermitix_net::UserInfo;

/// Host 信封（net parse_host_envelope：成功 code="ok"，data=业务体）。
fn envelope(data: serde_json::Value) -> String {
    serde_json::json!({"code":"ok","message":"","traceId":"t-book","data":data}).to_string()
}

/// 错误信封（Host 失败态：大写错误码 + message + traceId，04 §2.1）。
fn err_envelope(code: &str, message: &str) -> String {
    serde_json::json!({"code":code,"message":message,"traceId":"t-book-err"}).to_string()
}

/// 回填测试令牌（Bearer 注入；mockito 请求带 Authorization 头）。
async fn seed_tokens(client: &BookClient) {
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
}

/// net_to_book 全变体映射表（盘点 §1 错误码表 → BookError；实测枚举逐变体断言）。
#[test]
fn net_error_maps_full_variant_table() {
    assert_eq!(
        net_to_book(NetError::NotFound),
        BookError::NotFound(String::from("资源不存在"))
    );
    assert_eq!(
        net_to_book(NetError::Conflict),
        BookError::Conflict(String::from("操作冲突，请刷新后重试"))
    );
    assert_eq!(
        net_to_book(NetError::Validation(String::from("书籍 id 不能为空"))),
        BookError::Validation(String::from("书籍 id 不能为空"))
    );
    assert_eq!(net_to_book(NetError::Unauthorized), BookError::Unauthorized);
    assert_eq!(net_to_book(NetError::Forbidden), BookError::Forbidden);
    assert_eq!(
        net_to_book(NetError::RateLimited {
            retry_after: Some(9)
        }),
        BookError::RateLimited {
            retry_after_secs: Some(9)
        }
    );
    assert_eq!(
        net_to_book(NetError::RateLimited { retry_after: None }),
        BookError::RateLimited {
            retry_after_secs: None
        }
    );
    // 429 秒数必须保留（Retry-After 退避首选依据）
    assert_eq!(
        net_to_book(NetError::External),
        BookError::External {
            service: String::new(),
            message: String::from("外部依赖失败")
        }
    );
    assert_eq!(
        net_to_book(NetError::Internal(String::from("boom（traceId t1）"))),
        BookError::Internal(String::from("boom（traceId t1）"))
    );
    // pair TTL 60s：410 → Validation「配对已过期」（book 错误码集无 410，仍映射防未知错）
    assert_eq!(
        net_to_book(NetError::Gone),
        BookError::Validation(String::from("配对已过期，请重新发起"))
    );
    // 传输层/取消/限流器 → Internal 中文语义（NetError Display 口径平移）
    for (net_err, want) in [
        (NetError::Unreachable, "无法连接服务端"),
        (NetError::Timeout, "连接超时"),
        (NetError::Decode, "响应解析失败"),
        (NetError::RefreshFailed, "登录状态已失效，请重新登录"),
        (NetError::Aborted, "已取消"),
        (NetError::Busy, "请求队列繁忙"),
    ] {
        let mapped = net_to_book(net_err.clone());
        assert_eq!(
            mapped,
            BookError::Internal(String::from(want)),
            "{net_err:?} 应落 Internal({want})"
        );
    }
    // 补充口径：UnknownEntity（sync 域专用；book v1 无登记同步实体）
    // → Validation
    assert_eq!(
        net_to_book(NetError::UnknownEntity),
        BookError::Validation(String::from("同步实体无法识别"))
    );
}

/// 登录态失效双通道判据：Unauthorized 病态路 + Internal(规范文案) 主路均判
/// 失效；其余 Internal（普通传输错）不误判。
#[test]
fn session_expired_predicate_covers_both_channels() {
    assert!(BookError::Unauthorized.is_session_expired());
    assert!(
        net_to_book(NetError::RefreshFailed).is_session_expired(),
        "RefreshFailed 主通道应判登录态失效"
    );
    assert!(
        !net_to_book(NetError::Unreachable).is_session_expired(),
        "普通传输错不得误判登录态失效"
    );
    assert!(
        !BookError::Internal(String::from("响应解析失败")).is_session_expired(),
        "非规范文案 Internal 不得误判"
    );
    assert!(!BookError::NotFound(String::from("资源不存在")).is_session_expired());
    assert!(
        !BookError::Forbidden.is_session_expired(),
        "403 非登录态失效"
    );
}

/// user_message = Display（UI 直接展示，不解析内部结构）。
#[test]
fn user_message_is_display_text() {
    assert_eq!(
        BookError::NotFound(String::from("书籍不存在")).user_message(),
        "资源不存在: 书籍不存在"
    );
    assert_eq!(
        BookError::Conflict(String::from("操作冲突，请刷新后重试")).user_message(),
        "操作冲突: 操作冲突，请刷新后重试"
    );
    assert_eq!(
        BookError::RateLimited {
            retry_after_secs: Some(3)
        }
        .user_message(),
        "请求过于频繁，请稍后重试"
    );
    assert_eq!(
        BookError::Internal(String::from("无法连接服务端")).user_message(),
        "无法连接服务端"
    );
}

/// connect 的 URL 归一（B-11：补 scheme + 47850 默认端口、去尾斜杠）。
#[tokio::test]
async fn connect_normalizes_base_url() {
    let client = BookClient::connect("192.168.1.10").await.expect("connect");
    assert_eq!(client.base_url().as_str(), "http://192.168.1.10:47850/");
    let tls = BookClient::connect("https://nas.example/")
        .await
        .expect("connect");
    assert_eq!(tls.base_url().as_str(), "https://nas.example/");
    let custom = BookClient::connect("  http://10.0.0.5:8080 ")
        .await
        .expect("connect");
    assert_eq!(custom.base_url().as_str(), "http://10.0.0.5:8080/");
}

/// connect 对非法/空输入报 Validation（不静默回落默认地址）。
#[tokio::test]
async fn connect_rejects_garbage_with_validation() {
    for bad in ["   ", ":::", "http://"] {
        // ApiClient 无 Debug（reqwest 客户端句柄），用 err() 取错不要求 Ok 型 Debug
        let err = BookClient::connect(bad).await.err().expect("坏地址应报错");
        assert!(
            matches!(err, BookError::Validation(ref m) if m.contains("无法解析")),
            "{bad:?} → {err:?}"
        );
    }
}

/// connect_with_tokens 与 connect 同一装配，且共享入参令牌库（RT-4 D-RT-12：
/// app 阅读桥共享登录会话令牌快照源的前提——指针相等即同一分配）。
#[tokio::test]
async fn connect_with_tokens_shares_store() {
    let shared = Arc::new(TokenStore::new());
    let client = BookClient::connect_with_tokens("192.168.1.10", Arc::clone(&shared))
        .await
        .expect("connect_with_tokens");
    // tokens() 句柄与入参同一分配（共享登录会话快照源）。
    assert!(Arc::ptr_eq(&client.tokens(), &shared));
    assert_eq!(client.base_url().as_str(), "http://192.168.1.10:47850/");
    // connect 仍自建独立库（默认路径与共享路径共用装配）。
    let solo = BookClient::connect("192.168.1.10").await.expect("connect");
    assert!(
        !Arc::ptr_eq(&solo.tokens(), &shared),
        "connect 自建新库（不与共享库混用）"
    );
}

/// 请求选项助手组装的 opts 形态（method/path/queue/auth/body/raw_body/query）：
/// upload 行=query 元数据 + 裸字节体（非 multipart）；shelf 行=q/limit/offset；
/// progress PUT 行=JSON 体；DELETE 为冻结构保留零契约路由。
#[test]
fn request_opts_helpers_shape() {
    let o = get_opts("/api/books/b1", Queue::Interactive);
    assert_eq!(o.method.as_str(), "GET");
    assert_eq!(o.path, "/api/books/b1");
    assert_eq!(o.queue, Queue::Interactive);
    assert_eq!(o.auth, AuthMode::Bearer, "默认 Bearer（net 自动注入）");
    assert!(o.body.is_none() && o.raw_body.is_none() && o.query.is_empty() && !o.stream);

    // 盘点 §3 shelf 行：limit 默认 50 clamp 1..500、offset 默认 0、q LIKE 匹配
    // 无 total（T-BOO-05）——调用方透传，client 层只按传入序拼 query 不识语义
    let o = get_query_opts(
        "/api/books",
        &[("q", "三体"), ("limit", "50"), ("offset", "100")],
        Queue::Interactive,
    );
    assert_eq!(o.method.as_str(), "GET");
    assert_eq!(
        o.query,
        vec![
            (String::from("q"), String::from("三体")),
            (String::from("limit"), String::from("50")),
            (String::from("offset"), String::from("100")),
        ],
        "query 按传入序拼接（编码在 net build_url 才发生）"
    );

    // 盘点 §3 upload 行：query 元数据 title/author/format + raw octet-stream body
    // （P1-2 流式化：体为文件分块流，非整读 Vec）。
    let o = post_file_query_opts(
        "/api/books/upload",
        &[("title", "三体"), ("author", "刘慈欣"), ("format", "epub")],
        std::path::Path::new("/books/三体.epub"),
        "application/octet-stream",
        Queue::Background,
    );
    assert_eq!(o.method.as_str(), "POST");
    assert_eq!(o.queue, Queue::Background);
    assert_eq!(
        o.query,
        vec![
            (String::from("title"), String::from("三体")),
            (String::from("author"), String::from("刘慈欣")),
            (String::from("format"), String::from("epub")),
        ]
    );
    let raw = o.raw_body.as_ref().expect("upload 必须带裸字节体");
    match raw {
        hermitix_net::RawBody::File { path, content_type } => {
            assert_eq!(path, std::path::Path::new("/books/三体.epub"));
            assert_eq!(content_type, "application/octet-stream");
        }
        hermitix_net::RawBody::Bytes { .. } => panic!("book 上传当前产 File 变体"),
    }
    assert!(o.body.is_none(), "raw 与 JSON body 互斥（同给时 raw 优先）");

    // 盘点 §3 progress PUT 行：JSON 体 {position,percent}
    let o = put_json_opts(
        "/api/books/b1/progress",
        &serde_json::json!({"position": "chap-3", "percent": 42}),
        Queue::Interactive,
    )
    .expect("put opts");
    assert_eq!(o.method.as_str(), "PUT");
    assert_eq!(
        o.body
            .as_ref()
            .and_then(|b| b.get("position"))
            .and_then(|t| t.as_str()),
        Some("chap-3")
    );

    // 在役 6 路由零 DELETE 消费点（书籍维护 DELETE 属 planned 禁实现端点）——
    // delete_opts 为冻结构保留，opts 形态以合成路径抽验，不指涉任何契约路由
    let o = delete_opts("/api/books/_frozen-verb", Queue::Interactive);
    assert_eq!(o.method.as_str(), "DELETE");
    assert_eq!(o.path, "/api/books/_frozen-verb");
}

/// 门面动词冻结构（编译期存在性佐证）：引用即存在；async 泛型方法作 fn item
/// 取值不触发生成代码。四禁词动词（裸 POST / 流式 GET / presign PUT / 裸形态
/// post_raw）若被实现即违背派工单，禁词实现的 grep/编译期佐证见下一测试。
#[test]
fn frozen_verb_surface_compiles() {
    let _ = BookClient::get::<serde_json::Value>;
    let _ = BookClient::get_query::<serde_json::Value>;
    let _ = BookClient::post_json::<serde_json::Value, serde_json::Value>;
    let _ = BookClient::put_json::<serde_json::Value, serde_json::Value>;
    let _ = BookClient::post_file_query::<serde_json::Value>;
    let _ = BookClient::delete_req::<serde_json::Value>;
}

/// 禁词零命中自证：client 三文件源码（include_str 编译期载入）不得出现四禁词动词的
/// **实现**（`fn <verb>` 形态；doc 注释登记 planned 除外），也不得出现本批禁用语样
/// （拼接构造见下，防自检自命中）。
/// 检索针以拼接构造，防本测试自源码命中 include_str 自检。
#[test]
fn sources_carry_no_forbidden_verb_impls() {
    // 检索针拼接构造（防本测试自源码命中 include_str 自检；针样 = 三禁词动词的
    // fn 定义形态，注释与 doc 登记不涉 fn 故不复述其完整拼写）。
    // 口径：裸字节 POST 只禁**不带 query 的形态**；合法的上传动词签名以
    // query 后缀结尾，不会被本针误伤。
    let needles = [
        format!("fn {}{}", "post", "_raw("),
        format!("fn {}{}", "stream", "_get("),
        format!("fn {}{}", "put", "_presigned("),
    ];
    for src in [
        include_str!("mod.rs"),
        include_str!("auth.rs"),
        include_str!("discovery.rs"),
    ] {
        for needle in &needles {
            assert!(!src.contains(needle.as_str()), "禁词实现不得出现: {needle}");
        }
        // 禁词以拼接构造（防本测试自源码命中 include_str 自检）
        let banned = concat!("客户端", "权威");
        assert!(!src.contains(banned), "禁词不得出现");
    }
    // planned 端点注册须留在模块 doc（服务端零端点，禁实现禁预留死代码）
    assert!(include_str!("mod.rs").contains("planned 端点"));
}

/// upload 链路契约回归（盘点 §3 upload 行）：POST /api/books/upload = query 元数据
/// （title/author/format）+ raw octet-stream body → 200 Host data=Book 实体
/// （camelCase 八字段）。P1-2 流式化：体为文件分块流（net RawBody::File），
/// mockito 双匹配（query 三元组 + 完整字节体）防 query/body 形态漂移
/// （如复活 multipart）；fixture 落政策临时目录（R8）。
#[tokio::test]
async fn upload_file_query_returns_book_entity() {
    let mut server = mockito::Server::new_async().await;
    let dir = tempfile::tempdir_in(hermitix_core::tmp::unique("book-upload-fixture"))
        .expect("tempdir in policy dir");
    let file = dir.path().join("fake.epub");
    std::fs::write(&file, b"PK\x03\x04fake-epub-bytes").expect("write fixture");
    let m = server
        .mock("POST", "/api/books/upload")
        .match_query(mockito::Matcher::AllOf(vec![
            mockito::Matcher::UrlEncoded("title".into(), "三体".into()),
            mockito::Matcher::UrlEncoded("author".into(), "刘慈欣".into()),
            mockito::Matcher::UrlEncoded("format".into(), "epub".into()),
        ]))
        .match_body(mockito::Matcher::Exact(
            String::from_utf8_lossy(b"PK\x03\x04fake-epub-bytes").into_owned(),
        ))
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(envelope(serde_json::json!({
            "id": "b1",
            "userId": "u1",
            "title": "三体",
            "author": "刘慈欣",
            "format": "epub",
            "objectKey": "books/b1.epub",
            "fileSize": 4242,
            "createdAt": "2026-11-29T10:00:00Z"
        })))
        .expect(1)
        .create_async()
        .await;
    let client = BookClient::connect(server.url().as_str())
        .await
        .expect("client");
    seed_tokens(&client).await;
    let book: serde_json::Value = client
        .post_file_query(
            "/api/books/upload",
            &[("title", "三体"), ("author", "刘慈欣"), ("format", "epub")],
            &file,
            "application/octet-stream",
            Queue::Background,
        )
        .await
        .expect("upload 回 200 Book 实体");
    assert_eq!(book.get("id").and_then(|v| v.as_str()), Some("b1"));
    assert_eq!(book.get("title").and_then(|v| v.as_str()), Some("三体"));
    assert_eq!(book.get("fileSize").and_then(|v| v.as_i64()), Some(4242));
    m.assert_async().await;
}

/// upload dedup 跨用户误冲突（D-BOO-02）：409 CONFLICT 信封 → BookError::Conflict
/// （上层据此提示「重命名或换格式重试」）。
#[tokio::test]
async fn upload_conflict_maps_409() {
    let mut server = mockito::Server::new_async().await;
    let m = server
        .mock("POST", "/api/books/upload")
        // mockito path 匹配走 path_and_query（含 query）：无 match_query 时带
        // query 的请求将不匹配而落 501——本测试关注 409 映射，query 任意。
        .match_query(mockito::Matcher::Any)
        .with_status(409)
        .with_header("content-type", "application/json")
        .with_body(err_envelope("CONFLICT", "同名同大小书籍已存在"))
        .expect(1)
        .create_async()
        .await;
    let client = BookClient::connect(server.url().as_str())
        .await
        .expect("client");
    seed_tokens(&client).await;
    let dir = tempfile::tempdir_in(hermitix_core::tmp::unique("book-upload-fixture"))
        .expect("tempdir in policy dir");
    let file = dir.path().join("dup.epub");
    std::fs::write(&file, b"dup").expect("write fixture");
    let err = client
        .post_file_query::<serde_json::Value>(
            "/api/books/upload",
            &[("title", "三体"), ("author", "刘慈欣"), ("format", "epub")],
            &file,
            "application/octet-stream",
            Queue::Background,
        )
        .await
        .expect_err("dedup 命中应 409");
    assert!(
        matches!(err, BookError::Conflict(ref m) if m.contains("操作冲突")),
        "实际: {err:?}"
    );
    m.assert_async().await;
}

/// shelf 检索契约回归（盘点 §3 shelf 行）：GET /api/books?q/limit/offset →
/// Host data={items:[Book…],limit,offset}（**无 total**）。query 三元组匹配钉死
/// 传参形态；响应原样反序列化（client 层不识分页语义，深翻页归 M7-c）。
#[tokio::test]
async fn shelf_get_query_returns_items_without_total() {
    let mut server = mockito::Server::new_async().await;
    let m = server
        .mock("GET", "/api/books")
        .match_query(mockito::Matcher::AllOf(vec![
            mockito::Matcher::UrlEncoded("q".into(), "三体".into()),
            mockito::Matcher::UrlEncoded("limit".into(), "2".into()),
            mockito::Matcher::UrlEncoded("offset".into(), "0".into()),
        ]))
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(envelope(serde_json::json!({
            "items": [
                {"id":"b1","userId":"u1","title":"三体","author":"刘慈欣","format":"epub","objectKey":"books/b1.epub","fileSize":4242,"createdAt":"2026-11-29T10:00:00Z"},
                {"id":"b2","userId":"u1","title":"三体II·黑暗森林","author":"刘慈欣","format":"epub","objectKey":"books/b2.epub","fileSize":5151,"createdAt":"2026-11-28T10:00:00Z"}
            ],
            "limit": 2,
            "offset": 0
        })))
        .expect(1)
        .create_async()
        .await;
    let client = BookClient::connect(server.url().as_str())
        .await
        .expect("client");
    seed_tokens(&client).await;
    let page: serde_json::Value = client
        .get_query(
            "/api/books",
            &[("q", "三体"), ("limit", "2"), ("offset", "0")],
            Queue::Interactive,
        )
        .await
        .expect("shelf 检索");
    let items = page.get("items").and_then(|v| v.as_array()).expect("items");
    assert_eq!(items.len(), 2);
    assert!(page.get("total").is_none(), "响应无 total（T-BOO-05）");
    assert_eq!(
        page.get("limit").and_then(|v| v.as_i64()),
        Some(2),
        "limit 原样回包"
    );
    m.assert_async().await;
}

/// read 直链契约回归（盘点 §3 read 行）：GET /api/books/{id}/read → Host data=
/// presign JSON `{bookId,format,url,expiresInSeconds}`（TTL 900s；非 206 二进制，
/// Range 客户端自理）。
#[tokio::test]
async fn read_returns_presign_json() {
    let mut server = mockito::Server::new_async().await;
    let m = server
        .mock("GET", "/api/books/b1/read")
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(envelope(serde_json::json!({
            "bookId": "b1",
            "format": "epub",
            "url": "https://s3.example/books/b1.epub?X-Amz-Signature=abc",
            "expiresInSeconds": 900
        })))
        .expect(1)
        .create_async()
        .await;
    let client = BookClient::connect(server.url().as_str())
        .await
        .expect("client");
    seed_tokens(&client).await;
    let link: serde_json::Value = client
        .get("/api/books/b1/read", Queue::Interactive)
        .await
        .expect("read presign JSON");
    assert_eq!(link.get("bookId").and_then(|v| v.as_str()), Some("b1"));
    assert_eq!(
        link.get("expiresInSeconds").and_then(|v| v.as_i64()),
        Some(900),
        "TTL 900s（T-BOO-02）"
    );
    assert!(link
        .get("url")
        .and_then(|v| v.as_str())
        .is_some_and(|u| u.starts_with("https://")));
    m.assert_async().await;
}

/// progress GET 无记录默认形态（盘点 §3 progress GET 行，verified）：Host data=
/// `{bookId,position 空串,percent:0}`（非 404，非错误）——客户端按默认零进度呈现。
#[tokio::test]
async fn progress_get_default_when_unread() {
    let mut server = mockito::Server::new_async().await;
    let m = server
        .mock("GET", "/api/books/b2/progress")
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(envelope(serde_json::json!({
            "bookId": "b2",
            "position": "",
            "percent": 0
        })))
        .expect(1)
        .create_async()
        .await;
    let client = BookClient::connect(server.url().as_str())
        .await
        .expect("client");
    seed_tokens(&client).await;
    let progress: serde_json::Value = client
        .get("/api/books/b2/progress", Queue::Interactive)
        .await
        .expect("progress 默认态");
    assert_eq!(progress.get("percent").and_then(|v| v.as_i64()), Some(0));
    assert_eq!(
        progress.get("position").and_then(|v| v.as_str()),
        Some(""),
        "无记录 position 空串"
    );
    m.assert_async().await;
}

/// progress PUT 契约回归（盘点 §3 progress PUT 行，verified）：JSON 体
/// `{position,percent}` → Host data=ack 非实体 `{bookId,saved:true}`。
#[tokio::test]
async fn progress_put_ack_non_entity() {
    let mut server = mockito::Server::new_async().await;
    let m = server
        .mock("PUT", "/api/books/b1/progress")
        .match_body(mockito::Matcher::PartialJson(serde_json::json!({
            "position": "chap-3",
            "percent": 42
        })))
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(envelope(serde_json::json!({
            "bookId": "b1",
            "saved": true
        })))
        .expect(1)
        .create_async()
        .await;
    let client = BookClient::connect(server.url().as_str())
        .await
        .expect("client");
    seed_tokens(&client).await;
    let ack: serde_json::Value = client
        .put_json(
            "/api/books/b1/progress",
            &serde_json::json!({"position": "chap-3", "percent": 42}),
            Queue::Interactive,
        )
        .await
        .expect("progress PUT ack");
    assert_eq!(ack.get("saved").and_then(|v| v.as_bool()), Some(true));
    assert_eq!(ack.get("bookId").and_then(|v| v.as_str()), Some("b1"));
    m.assert_async().await;
}

/// 204 无体回归（DELETE 冻结构动词）：mockito 204 空响应（无 content-type，同
/// learn/music 配法）→ `Ok(None)`。钉住 net Host 信封对 204 空体落
/// `Internal("（HTTP 204）")` 后本层的回收口径——该分支若被删，本测试转红。
/// 合成路径 `/api/books/_frozen-verb`（book 在役零 DELETE，不指涉契约路由）。
#[tokio::test]
async fn delete_req_204_no_content_maps_none() {
    let mut server = mockito::Server::new_async().await;
    let m = server
        .mock("DELETE", "/api/books/_frozen-verb")
        .with_status(204)
        .expect(1)
        .create_async()
        .await;
    let client = BookClient::connect(server.url().as_str())
        .await
        .expect("client");
    seed_tokens(&client).await;
    let out: Option<serde_json::Value> = client
        .delete_req("/api/books/_frozen-verb", Queue::Interactive)
        .await
        .expect("204 无体应映射 Ok(None)，非 Err");
    assert!(out.is_none());
    m.assert_async().await;
}

/// D31 回归（Host DELETE 传输层 Decode 不得假成功）：`settle_delete` 纯函数
/// 直击——`Err(NetError::Decode)`（net `map_send_error` 的 `e.is_decode()`，
/// 响应体截断/分块非法、**状态码不可见**）必须透传为 `Err`，禁回收 Ok(None)
/// （否则服务端 5xx 的响应体读失败被粉饰为删除成功）。Null/204 两路径的
/// Ok(None) 回收口径同测不变式。
#[test]
fn settle_delete_transport_decode_surfaces_error() {
    let decode: Result<Option<serde_json::Value>, BookError> = settle_delete(Err(NetError::Decode));
    assert!(
        decode.is_err(),
        "传输层 Decode 状态码不可见，必须按真错误透传（禁 Ok(None) 假成功）"
    );
    assert!(
        settle_delete::<serde_json::Value>(Ok(serde_json::Value::Null))
            .unwrap()
            .is_none()
    );
    let internal_204: Result<Option<serde_json::Value>, BookError> =
        settle_delete(Err(NetError::Internal(String::from("（HTTP 204）"))));
    assert!(internal_204.unwrap().is_none());
}

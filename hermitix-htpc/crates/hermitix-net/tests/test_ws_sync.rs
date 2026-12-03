//! test_ws_sync：`/ws/sync` 客户端契约回归（04 §5；帧/心跳以服务端 LobbyWsHandler 实证为准）。
//!
//! 07 §7 口径：测试二进制内**进程内 in-process WS server**（tokio-tungstenite `accept_async`
//! 监听 127.0.0.1 临时端口），不存在「服务端不可达」分支，禁 ignore/early-return skip。
//!
//! 用例矩阵：
//! 1. 握手鉴权：无/空 token → server 裸 401 拒绝 upgrade → `NetError::Unauthorized`；
//!    带 token → 正常升级。
//! 2. 正常连接：Connected；server 推送 sync 同形 JSON → Push 事件字段（entity/entity_id/op/payload）解析正确。
//! 3. 心跳：server 对 `"ping"` 回 `"pong"`（实证帧格式）→ 客户端心跳周期内保持 Connected 并收 Pong。
//! 4. 断线重连：server 主动 drop → Disconnected → Reconnecting → 二次 accept 后 Connected
//!    并再收推送；`set_cursor`/`cursor` 游标往返。
//! 5. 取消：`close()` → channel 收 Disconnected、`is_alive()==false`、后续无事件（任务终止）。

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use hermitix_net::ws::{SyncWsClient, WsConfig, WsEvent};
use hermitix_net::NetError;
use serde_json::{json, Value};
use std::pin::Pin;
use std::task::{Context, Poll};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, ReadBuf};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;
use tokio_tungstenite::accept_async;
use tokio_tungstenite::tungstenite::Message;

/// 等待一个事件（5s 熔断；channel 关闭=失败）。
async fn next_event(rx: &mut mpsc::Receiver<WsEvent>, what: &str) -> WsEvent {
    tokio::time::timeout(Duration::from_secs(5), rx.recv())
        .await
        .unwrap_or_else(|_| panic!("等待 {what} 事件超时"))
        .unwrap_or_else(|| panic!("事件通道已关闭（等待 {what}）"))
}

/// 绑定 127.0.0.1 临时端口监听器（in-process server）。
async fn listener() -> (TcpListener, u16) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    (listener, port)
}

/// 读 HTTP 握手请求头（客户端首包只含握手请求，不会捎带数据帧）。
async fn read_head(stream: &mut TcpStream) -> String {
    let mut buf = [0u8; 1024];
    let mut head = String::new();
    while !head.contains("\r\n\r\n") {
        match stream.read(&mut buf).await {
            Ok(0) | Err(_) => break,
            Ok(n) => head.push_str(&String::from_utf8_lossy(&buf[..n])),
        }
    }
    head
}

/// 从握手头 query 段取 token 值（服务端 WsRouteAdapter 同口径：`token=` 起、
/// `&`/空白/换行止——请求行 `token=xxx HTTP/1.1` 必须在空格处截断）。
fn head_token(head: &str) -> Option<String> {
    let start = head.find("token=")? + 6;
    let rest = &head[start..];
    let end = rest.find(['&', ' ', '\r', '\n']).unwrap_or(rest.len());
    Some(rest[..end].to_string())
}

/// 拒绝 upgrade：裸 HTTP 401（客户端 `connect_async` → `tungstenite::Error::Http`）。
async fn reject_upgrade(stream: &mut TcpStream, status: u16, reason: &str) {
    let resp = format!(
        "HTTP/1.1 {status} {reason}\r\ncontent-length: 0\r\ncontent-type: text/plain\r\n\r\n"
    );
    let _ = stream.write_all(resp.as_bytes()).await;
    let _ = stream.flush().await;
}

/// 预读握手头的流：accept_async 之前**必须重放**已消费的请求字节，
/// 否则握手请求被提前读走，accept_async 永远等不到请求 → 双向死锁超时。
struct HeadReplay<S> {
    inner: S,
    head: Vec<u8>,
    pos: usize,
}

impl<S: AsyncRead + Unpin> AsyncRead for HeadReplay<S> {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        let this = self.get_mut();
        if this.pos < this.head.len() {
            let n = (this.head.len() - this.pos).min(buf.remaining());
            buf.put_slice(&this.head[this.pos..this.pos + n]);
            this.pos += n;
            return Poll::Ready(Ok(()));
        }
        Pin::new(&mut this.inner).poll_read(cx, buf)
    }
}

impl<S: AsyncWrite + Unpin> AsyncWrite for HeadReplay<S> {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        Pin::new(&mut self.get_mut().inner).poll_write(cx, buf)
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.get_mut().inner).poll_flush(cx)
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.get_mut().inner).poll_shutdown(cx)
    }
}

/// 升级后的 WS 流（经 HeadReplay 重放握手请求）。
type Upgraded = tokio_tungstenite::WebSocketStream<HeadReplay<TcpStream>>;

/// 读握手头（校验 token 匹配）并以重放字节完成 WS 升级。
async fn upgrade(mut sock: TcpStream, expected_token: &str) -> Upgraded {
    let head = read_head(&mut sock).await;
    assert!(
        head_token(&head).as_deref() == Some(expected_token),
        "握手应带 token={expected_token}，实际 {:?}",
        head_token(&head)
    );
    accept_async(HeadReplay {
        inner: sock,
        head: head.into_bytes(),
        pos: 0,
    })
    .await
    .expect("ws 升级应成功")
}

/// 单连接服务（test 1 用）：无/空 token → 裸 401 拒绝 upgrade；否则升级并保持到对端关闭。
async fn serve_once(mut sock: TcpStream) -> bool {
    let head = read_head(&mut sock).await;
    let token = head_token(&head);
    if token.as_deref().unwrap_or("").trim().is_empty() {
        reject_upgrade(&mut sock, 401, "Unauthorized").await;
        return false;
    }
    let Ok(ws) = accept_async(HeadReplay {
        inner: sock,
        head: head.into_bytes(),
        pos: 0,
    })
    .await
    else {
        return false;
    };
    let (mut sink, mut strm) = ws.split();
    let _ = sink.send(Message::text("welcome")).await;
    while strm.next().await.is_some() {}
    true
}

/// 断言事件匹配（不匹配即 panic 带实际值）。
macro_rules! expect {
    ($ev:expr, $pat:pat => $body:block) => {
        match $ev {
            $pat => $body,
            other => panic!("事件不匹配: {other:?}"),
        }
    };
}

// ---------------------------------------------------------------- 1. 握手鉴权

#[tokio::test]
async fn handshake_without_token_rejected_as_unauthorized() {
    let (listener, port) = listener().await;
    let conns = Arc::new(AtomicUsize::new(0));
    let conns_srv = Arc::clone(&conns);
    tokio::spawn(async move {
        loop {
            let (sock, _) = listener.accept().await.unwrap();
            conns_srv.fetch_add(1, Ordering::SeqCst);
            tokio::spawn(serve_once(sock));
        }
    });

    let cfg = WsConfig::new(format!("http://127.0.0.1:{port}"));
    // 空 token → 同步返回 Unauthorized（上层走 LogoutRequired，无重连风暴）。
    let dial = SyncWsClient::connect(cfg.clone(), String::new()).await;
    let err = match dial {
        Ok(_) => panic!("空 token 握手应被拒绝"),
        Err(e) => e,
    };
    assert!(
        matches!(err, NetError::Unauthorized),
        "空 token 应映射 Unauthorized，实际 {err:?}"
    );
    // 合法 token → 连接成功。
    let (handle, mut rx) = SyncWsClient::connect(cfg, "tok-ok".into())
        .await
        .expect("合法 token 应建连");
    expect!(next_event(&mut rx, "Connected").await, WsEvent::Connected => {});
    assert!(handle.is_alive());
    handle.close();
    assert!(!handle.is_alive());
    assert_eq!(
        conns.load(Ordering::SeqCst),
        2,
        "server 应见到两次连接（拒绝一次+成功一次）"
    );
}

// ---------------------------------------------------------------- 2. 正常连接 + 推送解析

#[tokio::test]
async fn connected_and_push_fields_parsed() {
    let (listener, port) = listener().await;
    tokio::spawn(async move {
        let (sock, _) = listener.accept().await.unwrap();
        let ws = upgrade(sock, "good").await;
        let (mut sink, mut strm) = ws.split();
        // welcome + sync push 同形帧（04 §3.4：entity/entity_id/op/payload）。
        let _ = sink.send(Message::text("welcome")).await;
        let push = json!({"entity": "game", "entity_id": "42", "op": "upsert", "payload": {"title": "h", "score": 9}})
            .to_string();
        let _ = sink.send(Message::text(push)).await;
        // 保持到对端关闭。
        while strm.next().await.is_some() {}
    });

    let cfg = WsConfig {
        heartbeat_secs: 60,
        stale_timeout_secs: 60,
        ..WsConfig::new(format!("http://127.0.0.1:{port}"))
    };
    let (handle, mut rx) = SyncWsClient::connect(cfg, "good".into())
        .await
        .expect("合法 token 应建连");

    expect!(next_event(&mut rx, "Connected").await, WsEvent::Connected => {});
    expect!(next_event(&mut rx, "Push").await, WsEvent::Push(push) => {
        assert_eq!(push.entity, "game");
        assert_eq!(push.entity_id, "42");
        assert_eq!(push.op, "upsert");
        assert_eq!(push.payload, json!({"title": "h", "score": 9}));
    });
    // 非结构化 relay（"welcome" 非 JSON）不应产生 Push 事件，也不应断开。
    assert!(handle.is_alive(), "收到 relay 帧后连接应保持");
    // P1-7：活句柄 gauge 可读（空闲队列零深度、累计零丢帧）。
    assert_eq!(handle.cmd_queue_len(), 0, "空闲会话命令队列深度应为 0");
    assert_eq!(handle.dropped_total(), 0, "无丢帧时累计计数为 0");
    handle.close();
}

// ---------------------------------------------------------------- 3. 心跳（ping → pong）

#[tokio::test]
async fn heartbeat_ping_pong_keeps_connection_alive() {
    let (listener, port) = listener().await;
    tokio::spawn(async move {
        let (sock, _) = listener.accept().await.unwrap();
        let ws = upgrade(sock, "hb").await;
        let (mut sink, mut strm) = ws.split();
        // 实证帧协议：客户端应用层发 "ping"（大小写不敏感）→ 服务端回 "pong"。
        while let Some(Ok(msg)) = strm.next().await {
            if let Message::Text(t) = msg {
                if t.trim().eq_ignore_ascii_case("ping") {
                    sink.send(Message::text("pong")).await.unwrap();
                }
            }
        }
    });

    let cfg = WsConfig {
        heartbeat_secs: 1,     // 1s 一个心跳周期，压缩测试时长
        stale_timeout_secs: 5, // 5s 僵死判定（远大于 2.6s 观察窗，不会误判）
        ..WsConfig::new(format!("http://127.0.0.1:{port}"))
    };
    let (handle, mut rx) = SyncWsClient::connect(cfg, "hb".into())
        .await
        .expect("合法 token 应建连");
    expect!(next_event(&mut rx, "Connected").await, WsEvent::Connected => {});

    // 观察窗 2.6s（覆盖 ≥2 个心跳周期）：应收到 Pong，且不得出现断开/失败。
    let mut got_pong = false;
    let deadline = tokio::time::Instant::now() + Duration::from_millis(2600);
    while tokio::time::Instant::now() < deadline {
        let left = deadline - tokio::time::Instant::now();
        match tokio::time::timeout(left, rx.recv()).await {
            Ok(Some(WsEvent::Pong)) => got_pong = true,
            Ok(Some(WsEvent::Connected)) => {}
            Ok(Some(other)) => panic!("心跳期内出现非预期事件: {other:?}"),
            Ok(None) => panic!("事件通道意外关闭"),
            Err(_) => break,
        }
    }
    assert!(got_pong, "心跳周期内应至少收到一次 pong");
    assert!(handle.is_alive(), "心跳正常时连接应保持");
    handle.close();
}

// ---------------------------------------------------------------- 4. 断线重连 + 游标往返

#[tokio::test]
async fn reconnect_after_server_drop_and_cursor_roundtrip() {
    let (listener, port) = listener().await;
    let conns = Arc::new(AtomicUsize::new(0));
    let conns_srv = Arc::clone(&conns);
    tokio::spawn(async move {
        loop {
            let (sock, _) = listener.accept().await.unwrap();
            let n = conns_srv.fetch_add(1, Ordering::SeqCst);
            tokio::spawn(async move {
                let ws = upgrade(sock, "re").await;
                let (mut sink, mut strm) = ws.split();
                // 先发一帧：客户端据此确认「鉴权通过的会话」（区别于零数据即关闭的鉴权拒绝）。
                let _ = sink.send(Message::text("welcome")).await;
                if n == 0 {
                    // 首连接：300ms 后服务端主动 drop（模拟网络中断）。
                    tokio::time::sleep(Duration::from_millis(300)).await;
                    return;
                }
                // 重连后的连接：推一帧 game delete。
                let push = json!({"entity": "game", "entity_id": "7", "op": "delete", "payload": Value::Null})
                    .to_string();
                let _ = sink.send(Message::text(push)).await;
                while strm.next().await.is_some() {}
            });
        }
    });

    let cfg = WsConfig {
        heartbeat_secs: 30,
        stale_timeout_secs: 30,
        backoff_initial_secs: 0, // 测试压缩：下限 50ms 仍防空转
        backoff_max_secs: 1,
        ..WsConfig::new(format!("http://127.0.0.1:{port}"))
    };
    let (handle, mut rx) = SyncWsClient::connect(cfg, "re".into())
        .await
        .expect("合法 token 应建连");

    expect!(next_event(&mut rx, "首连 Connected").await, WsEvent::Connected => {});
    expect!(next_event(&mut rx, "断线 Disconnected").await, WsEvent::Disconnected => {});
    expect!(next_event(&mut rx, "Reconnecting").await, WsEvent::Reconnecting { attempt } => {
        assert_eq!(attempt, 1, "首次重连 attempt=1");
    });
    expect!(next_event(&mut rx, "重连 Connected").await, WsEvent::Connected => {});
    expect!(next_event(&mut rx, "重连后 Push").await, WsEvent::Push(push) => {
        assert_eq!(push.entity, "game");
        assert_eq!(push.entity_id, "7");
        assert_eq!(push.op, "delete");
        assert_eq!(push.payload, Value::Null);
    });

    // last_server_cursor 存取往返（04 §5.4：上层凭此在重连后补 sync pull）。
    handle.set_cursor("c-1024");
    assert_eq!(handle.cursor().as_deref(), Some("c-1024"));
    assert_eq!(
        conns.load(Ordering::SeqCst),
        2,
        "server 应见到两次连接（断线重连）"
    );
    handle.close();
}

// ---------------------------------------------------------------- 5. 取消

#[tokio::test]
async fn close_terminates_tasks_and_emits_disconnected() {
    let (listener, port) = listener().await;
    let server = tokio::spawn(async move {
        let (sock, _) = listener.accept().await.unwrap();
        let ws = upgrade(sock, "cl").await;
        let (mut sink, mut strm) = ws.split();
        // close() 后 server 应观察到 close frame 或 EOF。
        let observed = strm.next().await;
        assert!(
            matches!(&observed, Some(Ok(Message::Close(_)))) || observed.is_none(),
            "close() 后 server 应收到 close frame 或 EOF，实际 {observed:?}"
        );
        let _ = sink.close().await;
    });

    let cfg = WsConfig {
        heartbeat_secs: 1,
        ..WsConfig::new(format!("http://127.0.0.1:{port}"))
    };
    let (handle, mut rx) = SyncWsClient::connect(cfg, "cl".into())
        .await
        .expect("合法 token 应建连");
    expect!(next_event(&mut rx, "Connected").await, WsEvent::Connected => {});

    handle.close();
    // close() 同步补发 Disconnected（取消可观测）。
    match tokio::time::timeout(Duration::from_secs(2), rx.recv()).await {
        Ok(Some(WsEvent::Disconnected)) => {}
        other => panic!("close() 后应收到 Disconnected，实际 {other:?}"),
    }
    assert!(!handle.is_alive(), "close() 后 is_alive 应为 false");
    // 后台任务已终止：后续无任何事件（800ms 无事件即通过）。
    assert!(
        tokio::time::timeout(Duration::from_millis(800), rx.recv())
            .await
            .is_err(),
        "close() 后不应再有事件（任务已终止）"
    );
    let _ = tokio::time::timeout(Duration::from_secs(5), server).await;
}

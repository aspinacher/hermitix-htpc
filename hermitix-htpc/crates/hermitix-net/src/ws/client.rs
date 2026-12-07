// net ws client+supervise (rule-22 split)
#[allow(unused_imports)]
use super::config::{WsConfig, WsEvent, WsPush, CMD_CHANNEL_CAP};
#[allow(unused_imports)]
use super::config::{WsConn, AUTH_CLOSE_GRACE, CONNECT_TIMEOUT, MIN_BACKOFF, UNAUTH_FAILED_MSG};
#[allow(unused_imports)]
use super::queue::CmdQueue;
#[allow(unused_imports)]
use super::queue::{WsHandle, WsShared};
#[allow(unused_imports)]
use crate::error::NetError;
#[allow(unused_imports)]
use futures_util::{SinkExt, StreamExt};
#[allow(unused_imports)]
use serde_json::Value;
#[allow(unused_imports)]
use std::collections::VecDeque;
#[allow(unused_imports)]
use std::pin::Pin;
#[allow(unused_imports)]
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
#[allow(unused_imports)]
use std::sync::{Arc, Mutex};
#[allow(unused_imports)]
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
#[allow(unused_imports)]
use tokio::sync::futures::Notified;
#[allow(unused_imports)]
use tokio::sync::{mpsc, Notify};
#[allow(unused_imports)]
use tokio::task::JoinHandle;
#[allow(unused_imports)]
use tokio_tungstenite::tungstenite::Message;
#[allow(unused_imports)]
use tokio_tungstenite::WebSocketStream;
#[allow(unused_imports)]
use url::Url;

/// WS 客户端门面（02 选型 #13：tokio-tungstenite；reqwest 0.12 无 WS 能力）。
///
/// 单例约束（04 §5.5）：同 base_url 单连接由**调用方**保证——每 Profile 只调一次
/// `connect`；切换 Profile 先 `close()` 旧句柄再建新连（防跨 Profile 事件串扰，N6 投影）。
pub struct SyncWsClient;

impl SyncWsClient {
    /// 建立 `/ws/sync` 会话。
    ///
    /// - 首连**同步拨号**：HTTP 401/403 → `NetError::Unauthorized`（上层立即走
    ///   `DomainEvent::LogoutRequired`，不进入后台重连风暴）；
    /// - 成功后续的读帧/心跳/断线重连全部在后台会话任务内托管，句柄随 `WsHandle` 生命周期。
    pub async fn connect(
        cfg: WsConfig,
        token: String,
    ) -> Result<(WsHandle, mpsc::Receiver<WsEvent>), NetError> {
        let url = build_url(&cfg, &token)
            .map_err(|e| NetError::Validation(format!("ws URL 无效: {e}")))?;
        let conn = dial(&url).await?;
        let (ev_tx, ev_rx) = mpsc::channel::<WsEvent>(256);
        let cmd = Arc::new(CmdQueue::new());
        let cmd_task = Arc::clone(&cmd);
        let shutdown = Arc::new(Notify::new());
        let cursor = Mutex::new(None);
        let alive = Arc::new(AtomicBool::new(false));
        let task = tokio::spawn(supervise(
            cfg,
            token,
            ev_tx.clone(),
            cmd_task,
            Arc::clone(&shutdown),
            Arc::clone(&alive),
            conn,
        ));
        let handle = WsHandle {
            inner: Arc::new(WsShared {
                cmd,
                ev_tx,
                shutdown,
                task: Mutex::new(Some(task)),
                cursor,
                alive,
            }),
        };
        Ok((handle, ev_rx))
    }
}

/// 同步拨号：HTTP 401/403 → Unauthorized（不重连）；其余网络失败 → Unreachable/Timeout。
pub async fn dial(url: &Url) -> Result<WsConn, NetError> {
    match tokio::time::timeout(
        CONNECT_TIMEOUT,
        tokio_tungstenite::connect_async(url.as_str()),
    )
    .await
    {
        Err(_) => Err(NetError::Timeout),
        Ok(Err(tungstenite_err)) => match &tungstenite_err {
            tokio_tungstenite::tungstenite::Error::Http(resp) => {
                let status = resp.status();
                if status == 401 || status == 403 {
                    Err(NetError::Unauthorized)
                } else {
                    tracing::warn!(task = "ws", status = status.as_u16(), "ws 握手 HTTP 拒绝");
                    Err(NetError::Unreachable)
                }
            }
            _ => Err(NetError::Unreachable),
        },
        Ok(Ok((stream, _resp))) => {
            tracing::debug!(task = "ws", host = %host_of(url), "ws 握手成功");
            Ok(stream)
        }
    }
}

/// 拼装 WS URL：http→ws / https→wss 规整 + token 仅走 query（服务端实证口径）。
pub fn build_url(cfg: &WsConfig, token: &str) -> Result<Url, String> {
    let raw = cfg.base_url.trim();
    if raw.is_empty() {
        return Err("base_url 为空".to_string());
    }
    let mut url = Url::parse(raw).map_err(|e| format!("base_url 解析失败: {e}"))?;
    let scheme = match url.scheme() {
        "http" => "ws",
        "https" => "wss",
        s @ ("ws" | "wss") => s,
        other => {
            return Err(format!(
                "不支持的 scheme: {other}（应为 http/https/ws/wss）"
            ))
        }
    }
    .to_string();
    url.set_scheme(&scheme)
        .map_err(|_| "scheme 规整失败（http→ws/https→wss）".to_string())?;
    let path = if cfg.path.trim().is_empty() {
        "/ws/sync"
    } else {
        cfg.path.trim()
    };
    url.set_path(path);
    // token 只经 query（WsRouteAdapter 从 requestUri 取，不读请求头）；日志禁打印全量 URL。
    url.query_pairs_mut().append_pair("token", token);
    Ok(url)
}

/// 日志用 host（绝不带 query：token 会落进程表是已知风险，只记 host:port）。
pub fn host_of(url: &Url) -> String {
    match url.port_or_known_default() {
        Some(port) => format!("{}:{port}", url.host_str().unwrap_or("?")),
        None => url.host_str().unwrap_or("?").to_string(),
    }
}

/// 指数退避（04 §5.4）：1s→2s→4s…封顶 30s，+20% jitter；下限 50ms 防空转。
pub fn backoff_delay(attempt: u32, initial_secs: u64, max_secs: u64) -> Duration {
    let shift = attempt.saturating_sub(1).min(20);
    let secs = initial_secs
        .max(1)
        .saturating_mul(1u64.checked_shl(shift).unwrap_or(u64::MAX));
    let base = Duration::from_secs(secs)
        .min(Duration::from_secs(max_secs.max(1)))
        .max(MIN_BACKOFF);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.subsec_nanos())
        .unwrap_or(0);
    base + jitter_up_to(base / 5, nanos)
}

/// 抖动值（上限 `cap`，u128 全程饱和运算）。
///
/// 修因（net 打磨轮 D11）：旧实现 `cap * nanos / 1_000_000_000` 走 `Duration * u32`
/// ——`std` 该实现是 `checked_mul().expect("overflow")`，当 `backoff_max_secs`
/// 超过 92s 时 `cap*1e9` 可越 `Duration::MAX`（约 1.8446e19ns）**panic**。退避是断线
/// 兜底路径，任何配置输入都不许 panic；`WsConfig` 字段公开，配置值不可假设。
pub fn jitter_up_to(cap: Duration, nanos: u32) -> Duration {
    let ns = cap.as_nanos() * u128::from(nanos) / 1_000_000_000;
    Duration::from_nanos(u64::try_from(ns).unwrap_or(u64::MAX))
}

/// 退避睡眠，可被取消（取消 → false：退出重连循环）。
pub async fn sleep_or_cancel(delay: Duration, notified: Pin<&mut Notified<'_>>) -> bool {
    tokio::select! {
        biased;
        _ = notified => false,
        _ = tokio::time::sleep(delay) => true,
    }
}

/// 会话主管任务：首连已由 `connect` 同步建好；本任务托管读循环/心跳/断线重连，
/// 直到 `close()`/Drop 取消或终态失败（鉴权失败/URL 非法）。
#[allow(clippy::too_many_lines, clippy::too_many_arguments)]
pub async fn supervise(
    cfg: WsConfig,
    token: String,
    ev_tx: mpsc::Sender<WsEvent>,
    cmd: Arc<CmdQueue>,
    shutdown: Arc<Notify>,
    alive: Arc<AtomicBool>,
    initial: WsConn,
) {
    let notified = shutdown.notified();
    tokio::pin!(notified);
    let mut attempt: u32 = 0; // 重连计数（Connected 时清零）
    let mut ws: Option<WsConn> = Some(initial);
    let stale_after = Duration::from_secs(cfg.stale_timeout_secs.max(1));
    let heartbeat = Duration::from_secs(cfg.heartbeat_secs.max(1));

    'outer: loop {
        if ws.is_none() {
            // —— 重连路径（04 §5.4：退避期间暂停 sync pull/outbox 重发等下游动作由上层观 Reconnecting 决定）
            attempt += 1;
            let delay = backoff_delay(attempt, cfg.backoff_initial_secs, cfg.backoff_max_secs);
            let _ = ev_tx.send(WsEvent::Reconnecting { attempt }).await;
            if !sleep_or_cancel(delay, notified.as_mut()).await {
                break 'outer;
            }
            let url = match build_url(&cfg, &token) {
                Ok(url) => url,
                Err(e) => {
                    let _ = ev_tx
                        .send(WsEvent::Failed(format!("ws URL 无效: {e}")))
                        .await;
                    break 'outer;
                }
            };
            match dial(&url).await {
                Err(NetError::Unauthorized) => {
                    let _ = ev_tx
                        .send(WsEvent::Failed(UNAUTH_FAILED_MSG.to_string()))
                        .await;
                    break 'outer;
                }
                Err(_) => continue 'outer, // 仍为 None → 下一轮再退避
                Ok(conn) => ws = Some(conn),
            }
        }
        let conn = ws.take().expect("ws 会话连接存在");
        let connected_at = Instant::now();
        let _ = ev_tx.send(WsEvent::Connected).await;
        attempt = 0;
        alive.store(true, Ordering::SeqCst);
        let (mut sink, mut strm) = conn.split();
        let mut tick = tokio::time::interval(heartbeat);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let mut last_rx = Instant::now();
        let mut got_data = false; // 是否收到过数据帧（区分「零数据即关闭=鉴权拒绝」）

        let reconnect = loop {
            // P1-1 降级观测：命令队列丢弃计数转事件（本轮迭代前累积的丢帧一次性告知，
            // 上层可触发补 pull / outbox 重发兜底）；正常路径零开销（swap 原子读）。
            let dropped = cmd.take_dropped();
            if dropped > 0 {
                let _ = ev_tx.send(WsEvent::CommandDropped { dropped }).await;
            }
            tokio::select! {
                biased;
                // 取消优先：close()/Drop → 收 close frame 意图并退出。
                _ = notified.as_mut() => {
                    let _ = sink.send(Message::Close(None)).await;
                    let _ = ev_tx.try_send(WsEvent::Disconnected);
                    break 'outer;
                }
                msg = strm.next() => match msg {
                    Some(Ok(Message::Text(t))) => {
                        last_rx = Instant::now();
                        got_data = true;
                        let trimmed = t.trim();
                        if trimmed.eq_ignore_ascii_case("pong") {
                            let _ = ev_tx.send(WsEvent::Pong).await;
                        } else if trimmed.eq_ignore_ascii_case("ping") {
                            // 服务端实证无反向 ping 路径；防御性回 pong，不丢连接。
                            let _ = sink.send(Message::text("pong")).await;
                        } else if let Some(push) = WsPush::parse(trimmed) {
                            let _ = ev_tx.send(WsEvent::Push(push)).await;
                        } else {
                            tracing::debug!(task = "ws", "ws relay 帧非结构化 JSON，已忽略（保留扩展点，be-03 §5）");
                        }
                    }
                    Some(Ok(Message::Ping(payload))) => {
                        // RFC 6455 层 ping：直接回 pong（不透传上层）。
                        last_rx = Instant::now();
                        let _ = sink.send(Message::Pong(payload)).await;
                    }
                    Some(Ok(Message::Pong(_))) => {
                        last_rx = Instant::now();
                        let _ = ev_tx.send(WsEvent::Pong).await;
                    }
                    Some(Ok(Message::Close(frame))) => {
                        let _ = sink.send(Message::Close(frame)).await;
                        if !got_data && connected_at.elapsed() < AUTH_CLOSE_GRACE {
                            // 握手后零数据帧即被关闭：服务端 onOpen 鉴权拒绝口径（LobbyWsHandler:350-365）。
                            let _ = ev_tx.send(WsEvent::Failed(UNAUTH_FAILED_MSG.to_string())).await;
                            break 'outer;
                        }
                        let _ = ev_tx.send(WsEvent::Disconnected).await;
                        break true;
                    }
                    Some(Err(e)) => {
                        if !got_data && connected_at.elapsed() < AUTH_CLOSE_GRACE {
                            let _ = ev_tx.send(WsEvent::Failed(format!("ws 握手读帧失败: {e}"))).await;
                            break 'outer;
                        }
                        let _ = ev_tx.send(WsEvent::Disconnected).await;
                        break true;
                    }
                    Some(Ok(_other)) => {
                        // Binary/Frame：服务端实证仅走文本 relay，二进制帧忽略不透传。
                        tracing::debug!(task = "ws", "ws 非文本帧已忽略（服务端口径文本 relay）");
                    }
                    None => {
                        let _ = ev_tx.send(WsEvent::Disconnected).await;
                        break true;
                    }
                },
                cmd = cmd.next() => {
                    // P1-1：有界 drop-oldest 队列；句柄 Drop 的关闭语义由取消分支
                    // （shutdown Notify）承担，原「cmd_rx recv()→None」分支随之删除。
                    if sink.send(Message::text(cmd.to_string())).await.is_err() {
                        let _ = ev_tx.send(WsEvent::Disconnected).await;
                        break true;
                    }
                },
                _ = tick.tick() => {
                    if last_rx.elapsed() >= stale_after {
                        // 60s 未收到任何帧 → 主动断开重连（onMessage 口径）。
                        let _ = sink.send(Message::Close(None)).await;
                        let _ = ev_tx.send(WsEvent::Disconnected).await;
                        break true;
                    }
                    // 应用层心跳：发 "ping"（大小写不敏感，LobbyWsHandler:369-373）。
                    if sink.send(Message::text("ping")).await.is_err() {
                        let _ = ev_tx.send(WsEvent::Disconnected).await;
                        break true;
                    }
                }
            }
        };
        alive.store(false, Ordering::SeqCst);
        if !reconnect {
            break 'outer;
        }
        // ws 仍为 None → 回到 loop 顶部走退避重连（attempt 已由顶部递增）。
    }
    alive.store(false, Ordering::SeqCst);
    cmd.close(); // P1-1：会话退出置位（send_frame 对死会话保持 Aborted 旧语义）
    tracing::info!(task = "ws", "ws 会话结束（重连任务退出）");
}

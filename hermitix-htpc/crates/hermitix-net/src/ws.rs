//! ws：`/ws/sync` 客户端（04 §5；帧格式/心跳/鉴权失败口径**以服务端源码实证为准**）。
//!
//! 服务端实证（LobbyEndpoints.java:336-399 + WsRouteAdapter.java:29-31 + WsSessionImpl）：
//! - 端点 `/ws/sync`，token **仅经 query `?token=`** 注入（宿主 `WsRouteAdapter` 从
//!   `requestUri` 截取 `token=`，**不读 Authorization 请求头**；方案卷 §2.5「Bearer 或
//!   `?token=`」在 WS 路径不适用 Bearer，按服务端口径实现）。
//! - 文本帧；应用层心跳：客户端发 `"ping"`（大小写不敏感），服务端回 `"pong"`；
//! - 其余文本=同 user_id 定向广播的**透传 relay，无结构化事件 schema**——客户端按
//!   `{entity/entity_id/op/payload}` 尽力解析（与 sync push 项同形，04 §3.4），非 JSON
//!   记日志不抛错（保留扩展点）；
//! - 鉴权失败（`onOpen` 无 token / authenticate 抛错即 `session.close()`）：以两路识别——
//!   ① HTTP upgrade 401/403（同步返回 `NetError::Unauthorized`）；② 握手成功后**零数据帧
//!   即被关闭**（异步路径 `WsEvent::Failed`，文案含 unauthorized）——均**不重连风暴**。
//!
//! 重连与恢复（04 §5.4）：断线指数退避 1s→2s→4s 封顶 30s + 20% jitter；重连后由上层经
//! `set_cursor`/`cursor` 提供 `last_server_cursor` 补 pull + 重发 outbox（本模块只存取游标）。
//!
//! 命令通道有界（P1-1）：`WsHandle::send_frame` → 会话任务的帧通道原为
//! `unbounded_channel`（写端阻塞于僵死 TCP 时无界积压）→ 改**有界 drop-oldest 队列**
//! `CmdQueue`（满丢最旧 + `WsEvent::CommandDropped` 事件；详见结构体 doc）。
//!
//! 队列长度埋点（P1-7）：`WsHandle::cmd_queue_len()` / `dropped_total()` 暴露
//! 有界队列当前深度与**累计**丢帧数——增量（本轮丢弃计数）由 `take_dropped`
//! swap 归零后转 `WsEvent::CommandDropped` 事件，与不回零的累计计数**解耦**：
//! 事件消费只要增量、埋点（07 §3.3「判别方法」队列深度 vs 物理占用相关性
//! 采样）要单调基线。`CMD_CHANNEL_CAP` 随之公开（护栏常量口径同 P1-1）。
//!
//! 日志铁律：token 只进 query、**禁入日志**——一律只记 host（`host_of`），绝不打印全量 URL。

use std::collections::VecDeque;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::Value;
use tokio::sync::futures::Notified;
use tokio::sync::{mpsc, Notify};
use tokio::task::JoinHandle;

use futures_util::{SinkExt, StreamExt};
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::WebSocketStream;
use url::Url;

use crate::error::NetError;

/// 拨号超时（避免 TCP connect 挂死阻碍取消，04 §5.4 恢复指标内）。
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// 退避下限（防 0 配置下的空转重连风暴）。
const MIN_BACKOFF: Duration = Duration::from_millis(50);
/// 「握手后零数据帧即被关闭」判为鉴权失败的最长会话龄（服务端 onOpen close 口径）。
const AUTH_CLOSE_GRACE: Duration = Duration::from_secs(5);
/// 鉴权失败事件文案（stable marker：上层 grep `unauthorized` 走 LogoutRequired）。
const UNAUTH_FAILED_MSG: &str = "ws 握手鉴权失败（401 / unauthorized，上层应触发 LogoutRequired）";
/// WS 命令通道容量（P1-1：原 `unbounded_channel` 无界积压 → 有界 + 慢速消费降级）。
///
/// 护栏常量（与 `TERMINAL_SNAPSHOT_CAP` 等同风格）：公开供上层算填充率
/// （P1-7 埋点 `len/cap`），非业务配置、不走 `WsConfig`。
pub const CMD_CHANNEL_CAP: usize = 256;

/// 服务端 WS 连接流类型（tokio-tungstenite 0.24 非 TLS 路径）。
type WsConn = WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

/// WS 连接与心跳配置（04 §5.2/§5.4；默认值取服务端 30s/60s 口径的保守客户端值）。
#[derive(Debug, Clone)]
pub struct WsConfig {
    /// base_url：`ws://host:port` 或 `http://host:port`（自动规整为 ws/wss）。
    pub base_url: String,
    /// WS 路径，默认 `/ws/sync`（LobbyEndpoints.java:104 注册实测）。
    pub path: String,
    /// 应用层心跳：客户端每 N 秒发 `"ping"`（服务端 30s 口径，取 25s）。
    pub heartbeat_secs: u64,
    /// 僵死判定：N 秒未收到任何帧 → 主动断开重连（onMessage 口径 60s）。
    pub stale_timeout_secs: u64,
    /// 重连退避初始秒（1s→2s→4s…封顶 `backoff_max_secs`，+20% jitter）。
    pub backoff_initial_secs: u64,
    /// 重连退避封顶秒（30s，be-03 口径 60s 由 net constants 收编，本实现取 30s）。
    pub backoff_max_secs: u64,
}

impl WsConfig {
    /// 以 base_url 建默认配置（其余项走 `Default`）。
    pub fn new(base_url: impl Into<String>) -> Self {
        WsConfig {
            base_url: base_url.into(),
            ..WsConfig::default()
        }
    }
}

impl Default for WsConfig {
    fn default() -> Self {
        WsConfig {
            base_url: String::new(),
            path: "/ws/sync".to_string(),
            heartbeat_secs: 25,
            stale_timeout_secs: 60,
            backoff_initial_secs: 1,
            backoff_max_secs: 30,
        }
    }
}

/// 推送帧（relay 透传，客户端侧尽力解析；字段以服务端实证「无 schema」下的兼容键解析）。
#[derive(Debug, Clone, PartialEq)]
pub struct WsPush {
    /// 实体域（取 JSON `entity`，无则取 `type`——04 §5.2 `ws::Event{type,payload}` 兼容）。
    pub entity: String,
    /// 实体 ID（取 `entity_id`，无则取 `id`）。
    pub entity_id: String,
    /// 操作类型（取 `op`，如 upsert/delete）。
    pub op: String,
    /// 负载（有 `payload` 键取其值，否则为整帧 JSON）。
    pub payload: Value,
}

impl WsPush {
    /// 解析一帧文本：非 JSON / 非对象 → `None`（上层记日志不抛错，保留扩展点）。
    pub fn parse(text: &str) -> Option<WsPush> {
        let value: Value = serde_json::from_str(text).ok()?;
        let obj = value.as_object()?;
        let pick = |keys: &[&str]| -> Option<String> {
            keys.iter().find_map(|k| obj.get(*k)).map(|v| match v {
                Value::String(s) => s.clone(),
                Value::Number(n) => n.to_string(),
                _ => String::new(),
            })
        };
        let entity = pick(&["entity", "type"]).unwrap_or_default();
        let entity_id = pick(&["entity_id", "id"]).unwrap_or_default();
        let op = pick(&["op", "operation"]).unwrap_or_default();
        let payload = obj.get("payload").cloned().unwrap_or(value);
        Some(WsPush {
            entity,
            entity_id,
            op,
            payload,
        })
    }

    /// 测试/预置用构造（空实体 + 给定 payload）。
    pub fn new(
        entity: impl Into<String>,
        entity_id: impl Into<String>,
        op: impl Into<String>,
        payload: Value,
    ) -> Self {
        WsPush {
            entity: entity.into(),
            entity_id: entity_id.into(),
            op: op.into(),
            payload,
        }
    }
}

/// WS 事件（消费者：同步触发器/设置页状态指示器/通知中心，04 §5.3）。
#[derive(Debug, Clone, PartialEq)]
pub enum WsEvent {
    /// 连接建立（含重连成功）。
    Connected,
    /// 服务端推送（relay 帧解析结果）。
    Push(WsPush),
    /// 应用层心跳响应（`pong` / WS 层 Pong）。
    Pong,
    /// 即将重连（断线退避中）。
    Reconnecting { attempt: u32 },
    /// 连接断开（将按配置退避重连）。
    Disconnected,
    /// 终态失败（不再重连：URL 非法 / 鉴权失败 / 句柄关闭竞态）。
    Failed(String),
    /// 命令通道降级观测（P1-1）：写端堆积超过 `CMD_CHANNEL_CAP` 时按
    /// drop-oldest 丢弃的最旧帧数。上层可据此触发补 pull / outbox 重发兜底
    /// （LWW 语义下最新态胜出，旧帧本可被补发覆盖）。
    CommandDropped { dropped: usize },
}

/// 有界命令队列（P1-1）：`WsHandle::send_frame`（同步写）→ 会话任务（读循环消费）的帧通道。
///
/// 替代原 `mpsc::unbounded_channel`：写端阻塞于僵死 TCP 时会无界积压。本结构：
/// - 满时**丢弃最旧**（drop-oldest）：同步发送方永不阻塞、不失败——LWW outbox
///   语义下最新态胜出，被弃最旧帧由上层 pull 补发兜底（计数转 `CommandDropped` 事件）；
/// - `close()` 由会话任务退出时置位（`send_frame` 对死会话保持旧的 `Aborted` 语义）；
/// - 纯数据结构（不持有事件通道）：`take_dropped` 供消费者在循环顶部转事件，
///   与 `ev_tx` 解耦、可脱离网络单测。
///
/// 双丢帧计数（P1-7）：`dropped` 为**增量**（`take_dropped` swap 归零，供
/// `CommandDropped` 事件）；`dropped_total` 为**累计**（只增不回零，供队列
/// 长度埋点做单调基线）。事件消费与埋点消费互不干扰。
struct CmdQueue {
    buf: Mutex<VecDeque<Value>>,
    dropped: AtomicUsize,
    dropped_total: AtomicUsize,
    closed: AtomicBool,
    notify: Notify,
}

impl CmdQueue {
    fn new() -> Self {
        CmdQueue {
            buf: Mutex::new(VecDeque::new()),
            dropped: AtomicUsize::new(0),
            dropped_total: AtomicUsize::new(0),
            closed: AtomicBool::new(false),
            notify: Notify::new(),
        }
    }

    /// 同步入队；已满 → 丢弃最旧并计数。会话已退出 → 静默拒收（`send_frame` 已先行
    /// 判 closed，此处仅兜竞态残帧）。**不同 await**：锁仅护住队列操作。
    fn push(&self, frame: Value) {
        let mut buf = match self.buf.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        if self.closed.load(Ordering::SeqCst) {
            return;
        }
        if buf.len() >= CMD_CHANNEL_CAP {
            buf.pop_front();
            self.dropped.fetch_add(1, Ordering::SeqCst);
            self.dropped_total.fetch_add(1, Ordering::SeqCst);
        }
        buf.push_back(frame);
        drop(buf);
        self.notify.notify_one();
    }

    /// 取一帧：**先查存量再等唤醒**——`notify_one` 仅存 1 个许可，若只依赖 await
    /// 会漏掉「push 发生在 notified 创建与 await 之间」的帧；存量优先则无竞态。
    async fn next(&self) -> Value {
        loop {
            let notified = self.notify.notified();
            tokio::pin!(notified);
            if let Some(frame) = self.pop_front() {
                return frame;
            }
            notified.await;
        }
    }

    fn pop_front(&self) -> Option<Value> {
        let mut buf = match self.buf.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        buf.pop_front()
    }

    /// 取出并清零丢弃计数（消费者转 `WsEvent::CommandDropped`）。
    fn take_dropped(&self) -> usize {
        self.dropped.swap(0, Ordering::SeqCst)
    }

    /// 会话任务退出置位；同时唤醒可能在 `next()` 等待的消费者（兜底，正常路径由
    /// shutdown Notify 分支退出）。
    fn close(&self) {
        self.closed.store(true, Ordering::SeqCst);
        self.notify.notify_waiters();
    }

    /// 会话是否已退出（`send_frame` 据此保持旧 `Aborted` 语义）。
    fn is_closed(&self) -> bool {
        self.closed.load(Ordering::SeqCst)
    }

    /// 当前队列深度（P1-7 埋点用：`WsHandle::cmd_queue_len` 数据源；原
    /// `#[cfg(test)]` 门控随句柄观测面对上层开放）。
    fn len(&self) -> usize {
        let buf = match self.buf.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        buf.len()
    }

    /// 累计丢弃计数（P1-7 埋点用：跨重连/整会话生命周期**不回零**——埋点要
    /// 单调基线，与 swap 归零的 `take_dropped` 增量解耦）。
    fn dropped_total(&self) -> usize {
        self.dropped_total.load(Ordering::SeqCst)
    }
}

/// WS 会话句柄：`close()`/Drop 即取消全部后台任务（上层可入 `NetBackgroundTasks` 统一 abort，04 §5.5）。
///
/// 取消安全：句柄持有 `Notify` + 会话 `JoinHandle`；读循环/心跳在同一 `select!` 上
/// 监听取消，`close()` 先置终态事件再 abort，不存在悬挂任务或写半帧。
pub struct WsHandle {
    inner: Arc<WsShared>,
}

struct WsShared {
    /// 应用层帧下发通道（有界 drop-oldest 队列；投递给当前连接的写端，P1-1）。
    cmd: Arc<CmdQueue>,
    /// 事件通道克隆（close() 同步补发 `Disconnected`，保证取消可观测）。
    ev_tx: mpsc::Sender<WsEvent>,
    /// 取消广播。
    shutdown: Arc<Notify>,
    /// 会话任务句柄（取消时 abort）。
    task: Mutex<Option<JoinHandle<()>>>,
    /// `last_server_cursor`（上层断线时提供；单调不回退由上层持久化保证，04 §3.4）。
    cursor: Mutex<Option<String>>,
    /// 连接存活标记（Connected 期间 true）。
    alive: Arc<AtomicBool>,
}

impl WsHandle {
    /// 下发一帧应用层数据（`Value` → Text 帧）；会话已退出 → `NetError::Aborted`。
    ///
    /// P1-1：通道有界（`CMD_CHANNEL_CAP`），写端过载时按 drop-oldest 静默丢弃最旧帧
    /// （`WsEvent::CommandDropped` 事件告知上层）——同步写方永不阻塞。
    pub fn send_frame(&self, frame: Value) -> Result<(), NetError> {
        if self.inner.cmd.is_closed() {
            return Err(NetError::Aborted);
        }
        self.inner.cmd.push(frame);
        Ok(())
    }

    /// 优雅关闭：channel 收到 `Disconnected`，后台任务终止。
    pub fn close(&self) {
        self.shutdown_now();
    }

    /// 连接是否存活（Connected 且未 close/失败）。
    pub fn is_alive(&self) -> bool {
        self.inner.alive.load(Ordering::SeqCst)
    }

    /// 命令通道当前深度（P1-7 埋点：07 §3.3「判别方法」队列长度观测源；
    /// 有界 cap = `CMD_CHANNEL_CAP`，`len == cap` 即满队降级中）。
    pub fn cmd_queue_len(&self) -> usize {
        self.inner.cmd.len()
    }

    /// 命令通道累计丢弃帧数（P1-7 埋点：只增不回零的单调基线；增量事件见
    /// `WsEvent::CommandDropped`，两者计数解耦互不影响）。
    pub fn dropped_total(&self) -> usize {
        self.inner.cmd.dropped_total()
    }

    /// 设置 `last_server_cursor`（上层断线/恢复时调用，恢复语义 04 §5.4）。
    pub fn set_cursor(&self, cursor: impl Into<String>) {
        match self.inner.cursor.lock() {
            Ok(mut slot) => *slot = Some(cursor.into()),
            Err(poisoned) => {
                let mut slot = poisoned.into_inner();
                *slot = Some(cursor.into());
            }
        }
    }

    /// 读取 `last_server_cursor`（重连后上层凭此补 `GET /api/sync/pull`）。
    pub fn cursor(&self) -> Option<String> {
        match self.inner.cursor.lock() {
            Ok(slot) => slot.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        }
    }

    fn shutdown_now(&self) {
        self.inner.alive.store(false, Ordering::SeqCst);
        // 先补发终态事件（同步、确定性的），再 abort；race 下重复事件由上层幂等消费。
        let _ = self.inner.ev_tx.try_send(WsEvent::Disconnected);
        if let Ok(mut slot) = self.inner.task.lock() {
            if let Some(task) = slot.take() {
                task.abort();
            }
        }
        self.inner.shutdown.notify_one();
    }
}

impl Drop for WsHandle {
    fn drop(&mut self) {
        // 句柄入 NetBackgroundTasks 前被丢弃时同样收尾：任务不悬挂。
        self.shutdown_now();
    }
}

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
async fn dial(url: &Url) -> Result<WsConn, NetError> {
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
fn build_url(cfg: &WsConfig, token: &str) -> Result<Url, String> {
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
fn host_of(url: &Url) -> String {
    match url.port_or_known_default() {
        Some(port) => format!("{}:{port}", url.host_str().unwrap_or("?")),
        None => url.host_str().unwrap_or("?").to_string(),
    }
}

/// 指数退避（04 §5.4）：1s→2s→4s…封顶 30s，+20% jitter；下限 50ms 防空转。
fn backoff_delay(attempt: u32, initial_secs: u64, max_secs: u64) -> Duration {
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
fn jitter_up_to(cap: Duration, nanos: u32) -> Duration {
    let ns = cap.as_nanos() * u128::from(nanos) / 1_000_000_000;
    Duration::from_nanos(u64::try_from(ns).unwrap_or(u64::MAX))
}

/// 退避睡眠，可被取消（取消 → false：退出重连循环）。
async fn sleep_or_cancel(delay: Duration, notified: Pin<&mut Notified<'_>>) -> bool {
    tokio::select! {
        biased;
        _ = notified => false,
        _ = tokio::time::sleep(delay) => true,
    }
}

/// 会话主管任务：首连已由 `connect` 同步建好；本任务托管读循环/心跳/断线重连，
/// 直到 `close()`/Drop 取消或终态失败（鉴权失败/URL 非法）。
#[allow(clippy::too_many_lines, clippy::too_many_arguments)]
async fn supervise(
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

#[cfg(test)]
mod tests {
    use super::*;

    /// P1-1 回归：命令队列满时丢最旧、留最新、按序可取，丢帧计数可读。
    #[tokio::test]
    async fn cmd_queue_full_drops_oldest_and_counts() {
        let q = CmdQueue::new();
        let total = CMD_CHANNEL_CAP + 8;
        for i in 0..total {
            q.push(serde_json::json!(i));
        }
        assert_eq!(q.len(), CMD_CHANNEL_CAP, "队列应封顶在 cap");
        assert_eq!(q.take_dropped(), 8, "应丢最旧 8 帧");
        assert_eq!(q.take_dropped(), 0, "计数取出后清零");
        for i in 8..total {
            assert_eq!(q.next().await, serde_json::json!(i), "留存帧应按插入序");
        }
    }

    /// P1-1 回归：消费者先于 push 进入 await 也不丢帧（存量优先 + 通知许可）。
    #[tokio::test]
    async fn cmd_queue_next_wakes_on_late_push() {
        let q = Arc::new(CmdQueue::new());
        let consumer = {
            let q = Arc::clone(&q);
            tokio::spawn(async move { q.next().await })
        };
        tokio::time::sleep(Duration::from_millis(30)).await; // 确保消费者已入 await
        q.push(serde_json::json!("late"));
        let got = tokio::time::timeout(Duration::from_secs(2), consumer)
            .await
            .expect("迟到的 push 应唤醒消费者")
            .expect("消费者任务不应 panic");
        assert_eq!(got, serde_json::json!("late"));
        // 连续多帧仅存 1 个许可时，第二帧须即时可得（存量优先，不经 await）。
        q.push(serde_json::json!(1));
        q.push(serde_json::json!(2));
        assert_eq!(q.next().await, serde_json::json!(1));
        assert_eq!(q.next().await, serde_json::json!(2));
    }

    /// P1-1 回归：会话退出置位后 send_frame 侧拒收（旧 Aborted 语义）。
    #[tokio::test]
    async fn cmd_queue_close_rejects_further_push() {
        let q = CmdQueue::new();
        q.push(serde_json::json!("before"));
        q.close();
        assert!(q.is_closed());
        q.push(serde_json::json!("after"));
        assert_eq!(q.len(), 1, "关闭后入队应被拒");
        assert_eq!(
            q.next().await,
            serde_json::json!("before"),
            "关闭前帧仍可取"
        );
    }

    /// P1-7 回归：队列深度 gauge + 累计丢帧（不回零）与增量计数（take_dropped
    /// swap 归零）解耦——埋点要单调基线，事件只要增量。
    #[tokio::test]
    async fn cmd_queue_gauge_len_and_cumulative_dropped() {
        let q = CmdQueue::new();
        assert_eq!(q.len(), 0, "空队深度为 0");
        assert_eq!(q.dropped_total(), 0, "无丢帧累计为 0");
        for i in 0..CMD_CHANNEL_CAP {
            q.push(serde_json::json!(i));
        }
        assert_eq!(q.len(), CMD_CHANNEL_CAP, "depth 封顶 cap");
        assert_eq!(q.dropped_total(), 0, "未越顶不得计丢帧");
        q.push(serde_json::json!("overflow"));
        assert_eq!(q.len(), CMD_CHANNEL_CAP, "越顶丢弃最旧后 depth 仍封顶");
        assert_eq!(q.dropped_total(), 1, "累计计数越顶即 +1");
        // 增量取出归零（事件语义）不影响累计基线（埋点语义）
        assert_eq!(q.take_dropped(), 1);
        assert_eq!(q.take_dropped(), 0, "增量归零");
        assert_eq!(q.dropped_total(), 1, "累计不回零");
        // 消费一帧腾出空位后再越顶：depth 仍封顶、累计继续累加
        let _ = q.next().await;
        for i in 0..4 {
            q.push(serde_json::json!(i));
        }
        assert_eq!(q.len(), CMD_CHANNEL_CAP, "depth 仍封顶");
        assert_eq!(q.dropped_total(), 4, "累计跨消费窗口继续累加（1+3）");
    }

    #[test]
    fn push_parse_sync_item_shape() {
        let push = WsPush::parse(
            r#"{"entity":"game","entity_id":"42","op":"upsert","payload":{"title":"h"}}"#,
        )
        .expect("结构化帧应可解析");
        assert_eq!(push.entity, "game");
        assert_eq!(push.entity_id, "42");
        assert_eq!(push.op, "upsert");
        assert_eq!(push.payload, serde_json::json!({"title": "h"}));
    }

    #[test]
    fn push_parse_type_aliases_and_bare_object() {
        // 04 §5.2 ws::Event{type,payload} 兼容键
        let typed = WsPush::parse(r#"{"type":"library_changed","payload":{"id":7}}"#).unwrap();
        assert_eq!(typed.entity, "library_changed");
        assert_eq!(typed.payload, serde_json::json!({"id": 7}));
        // 无 payload 键 → 负载取整帧
        let bare = WsPush::parse(r#"{"entity":"media","entity_id":"a1","op":"delete"}"#).unwrap();
        assert_eq!(bare.op, "delete");
        assert_eq!(bare.payload["entity"], "media");
        // 数字 id
        let numeric = WsPush::parse(r#"{"entity":"game","entity_id":42,"op":"delete"}"#).unwrap();
        assert_eq!(numeric.entity_id, "42");
    }

    #[test]
    fn push_parse_rejects_non_json_and_non_object() {
        assert!(WsPush::parse("hello relay").is_none());
        assert!(WsPush::parse("[1,2,3]").is_none());
        assert!(WsPush::parse("not-json").is_none());
    }

    #[test]
    fn build_url_rewrites_scheme_and_puts_token_in_query_only() {
        let cfg = WsConfig::new("http://hermitix.local:8080");
        let url = build_url(&cfg, "tok-123").unwrap();
        assert_eq!(url.scheme(), "ws");
        assert_eq!(url.path(), "/ws/sync");
        assert_eq!(url.query(), Some("token=tok-123"));
        // token 百分号编码（含特殊字符不外泄/不破坏 URL）
        let enc = build_url(&cfg, "a b&c=d").unwrap();
        // form 编码口径：空格 → '+'，& → %26，= → %3D（query_pairs 标准序列化）。
        assert_eq!(enc.query(), Some("token=a+b%26c%3Dd"));
        // https → wss
        let tls = WsConfig::new("https://hermitix.local");
        assert_eq!(build_url(&tls, "t").unwrap().scheme(), "wss");
        // 空/坏 base_url → Err
        assert!(build_url(&WsConfig::default(), "t").is_err());
        assert!(build_url(&WsConfig::new("ftp://x"), "t").is_err());
    }

    #[test]
    fn host_of_never_leaks_token() {
        let url = build_url(&WsConfig::new("http://h:9"), "secret-token").unwrap();
        let host = host_of(&url);
        assert_eq!(host, "h:9");
        assert!(!host.contains("secret"));
    }

    #[test]
    fn backoff_grows_and_caps_with_jitter() {
        let d1 = backoff_delay(1, 1, 30);
        assert!(d1 >= Duration::from_millis(1000) && d1 <= Duration::from_millis(1200));
        let d2 = backoff_delay(2, 1, 30);
        assert!(d2 >= Duration::from_millis(2000) && d2 <= Duration::from_millis(2400));
        let d9 = backoff_delay(9, 1, 30);
        // 封顶 30s + 20% jitter；1<<9 已远超封顶
        assert!(d9 >= Duration::from_secs(30) && d9 <= Duration::from_millis(36_000));
        // 下限 50ms：0 初始也不空转
        assert!(backoff_delay(1, 0, 30) >= MIN_BACKOFF);
        assert!(backoff_delay(1, 0, 0) >= MIN_BACKOFF);
    }

    #[test]
    fn backoff_extreme_max_secs_never_panics_and_bounded() {
        // D11 回归：旧 `(base/5) * nanos` 的 Duration*u32 在 base>92s 时可溢出
        // panic（jitter_up_to u128 饱和后修复）。构造 base 越过 92s 的组合
        // （attempt 抬升 × 大 max 封顶），退避值仍须落在 [base, base+base/5]
        // 有界区间，任何 subsec_nanos 抽签都不许 panic。
        for max in [93u64, 1_000, 1_000_000_000] {
            for attempt in [1u32, 8, 20] {
                let cap_secs = 1u64 << (attempt - 1).min(20);
                let base = Duration::from_secs(cap_secs)
                    .min(Duration::from_secs(max.max(1)))
                    .max(MIN_BACKOFF);
                let d = backoff_delay(attempt, 1, max);
                assert!(d >= base, "max={max} attempt={attempt} 不小于 base");
                assert!(
                    d <= base + base / 5,
                    "max={max} attempt={attempt} 不超 base+20%"
                );
            }
        }
        // 默认域值行为不变：1s/2s/30s 封顶 + jitter 区间回归
        assert!(backoff_delay(1, 1, 30) <= Duration::from_millis(1200));
        assert!(backoff_delay(9, 1, 30) <= Duration::from_millis(36_000));
    }
}

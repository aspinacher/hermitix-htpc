// net ws config+events (rule-22 split)
#[allow(unused_imports)]
use super::queue::WsHandle;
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

/// 拨号超时（避免 TCP connect 挂死阻碍取消，04 §5.4 恢复指标内）。
pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// 退避下限（防 0 配置下的空转重连风暴）。
pub const MIN_BACKOFF: Duration = Duration::from_millis(50);
/// 「握手后零数据帧即被关闭」判为鉴权失败的最长会话龄（服务端 onOpen close 口径）。
pub const AUTH_CLOSE_GRACE: Duration = Duration::from_secs(5);
/// 鉴权失败事件文案（stable marker：上层 grep `unauthorized` 走 LogoutRequired）。
pub const UNAUTH_FAILED_MSG: &str =
    "ws 握手鉴权失败（401 / unauthorized，上层应触发 LogoutRequired）";
/// WS 命令通道容量（P1-1：原 `unbounded_channel` 无界积压 → 有界 + 慢速消费降级）。
///
/// 护栏常量（与 `TERMINAL_SNAPSHOT_CAP` 等同风格）：公开供上层算填充率
/// （P1-7 埋点 `len/cap`），非业务配置、不走 `WsConfig`。
pub const CMD_CHANNEL_CAP: usize = 256;

/// 服务端 WS 连接流类型（tokio-tungstenite 0.24 非 TLS 路径）。
pub type WsConn = WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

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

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
use serde_json::Value;
#[allow(unused_imports)]
use tokio::sync::futures::Notified;
#[allow(unused_imports)]
use tokio::sync::{mpsc, Notify};
#[allow(unused_imports)]
use tokio::task::JoinHandle;

#[allow(unused_imports)]
use futures_util::{SinkExt, StreamExt};
#[allow(unused_imports)]
use tokio_tungstenite::tungstenite::Message;
#[allow(unused_imports)]
use tokio_tungstenite::WebSocketStream;
#[allow(unused_imports)]
use url::Url;

#[allow(unused_imports)]
use crate::error::NetError;

pub mod client;
pub mod config;
pub mod queue;

pub use client::SyncWsClient;
pub use config::{WsConfig, WsEvent, WsPush, CMD_CHANNEL_CAP};
pub use queue::WsHandle;

#[path = "ws/tests.rs"]
#[cfg(test)]
mod tests;

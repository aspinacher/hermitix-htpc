// net ws queue+handle (rule-22 split)
#[allow(unused_imports)]
use super::config::{WsConfig, WsEvent, WsPush, CMD_CHANNEL_CAP};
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
pub struct CmdQueue {
    buf: Mutex<VecDeque<Value>>,
    dropped: AtomicUsize,
    dropped_total: AtomicUsize,
    closed: AtomicBool,
    notify: Notify,
}

impl Default for CmdQueue {
    fn default() -> Self {
        Self {
            buf: Mutex::new(VecDeque::new()),
            dropped: AtomicUsize::new(0),
            dropped_total: AtomicUsize::new(0),
            closed: AtomicBool::new(false),
            notify: Notify::new(),
        }
    }
}

impl CmdQueue {
    pub fn new() -> Self {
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
    pub fn push(&self, frame: Value) {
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
    pub async fn next(&self) -> Value {
        loop {
            let notified = self.notify.notified();
            tokio::pin!(notified);
            if let Some(frame) = self.pop_front() {
                return frame;
            }
            notified.await;
        }
    }

    pub fn pop_front(&self) -> Option<Value> {
        let mut buf = match self.buf.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        buf.pop_front()
    }

    /// 取出并清零丢弃计数（消费者转 `WsEvent::CommandDropped`）。
    pub fn take_dropped(&self) -> usize {
        self.dropped.swap(0, Ordering::SeqCst)
    }

    /// 会话任务退出置位；同时唤醒可能在 `next()` 等待的消费者（兜底，正常路径由
    /// shutdown Notify 分支退出）。
    pub fn close(&self) {
        self.closed.store(true, Ordering::SeqCst);
        self.notify.notify_waiters();
    }

    /// 会话是否已退出（`send_frame` 据此保持旧 `Aborted` 语义）。
    pub fn is_closed(&self) -> bool {
        self.closed.load(Ordering::SeqCst)
    }

    /// 当前队列深度（P1-7 埋点用：`WsHandle::cmd_queue_len` 数据源；原
    /// `#[cfg(test)]` 门控随句柄观测面对上层开放）。
    pub fn len(&self) -> usize {
        let buf = match self.buf.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        buf.len()
    }

    /// 空队列判定（clippy len_without_is_empty 配对）。
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// 累计丢弃计数（P1-7 埋点用：跨重连/整会话生命周期**不回零**——埋点要
    /// 单调基线，与 swap 归零的 `take_dropped` 增量解耦）。
    pub fn dropped_total(&self) -> usize {
        self.dropped_total.load(Ordering::SeqCst)
    }
}

/// WS 会话句柄：`close()`/Drop 即取消全部后台任务（上层可入 `NetBackgroundTasks` 统一 abort，04 §5.5）。
///
/// 取消安全：句柄持有 `Notify` + 会话 `JoinHandle`；读循环/心跳在同一 `select!` 上
/// 监听取消，`close()` 先置终态事件再 abort，不存在悬挂任务或写半帧。
pub struct WsHandle {
    pub inner: Arc<WsShared>,
}

pub struct WsShared {
    /// 应用层帧下发通道（有界 drop-oldest 队列；投递给当前连接的写端，P1-1）。
    pub cmd: Arc<CmdQueue>,
    /// 事件通道克隆（close() 同步补发 `Disconnected`，保证取消可观测）。
    pub ev_tx: mpsc::Sender<WsEvent>,
    /// 取消广播。
    pub shutdown: Arc<Notify>,
    /// 会话任务句柄（取消时 abort）。
    pub task: Mutex<Option<JoinHandle<()>>>,
    /// `last_server_cursor`（上层断线时提供；单调不回退由上层持久化保证，04 §3.4）。
    pub cursor: Mutex<Option<String>>,
    /// 连接存活标记（Connected 期间 true）。
    pub alive: Arc<AtomicBool>,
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

    pub fn shutdown_now(&self) {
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

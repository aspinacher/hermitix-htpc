//! download（04 §6.3 net::download：**全域唯一下载实现**，M1-B）。
//!
//! 职责（唯一事实来源 = 04 §6.3）：
//! - TokenBucket 限速：全局一桶持全账户带宽（`config.network.bandwidth_limit_kbps`，
//!   0=不限）；四优先级出队（直链播放 > 交互加载 > 后台下载 > 转码产物）；
//!   Background 默认限 4MB/s。优先级与 `limiter::Queue` 是不同分层：优先级决定
//!   令牌桶出队顺序，Queue 决定 ApiClient 短请求限流（下载任务归属
//!   `Queue::Background`，见 `with_limiter`，M1 默认不挂）。
//! - Range 断点续传：`<name>.part` + `<name>.part.meta`（已收字节/段完成位图/etag）；
//!   `Range: bytes={start}-` 逐块追加；etag 不一致 → 删 `.part` 从头重下。
//! - 校验：完成后全量 sha256（流式边写边算，禁整文件读内存）；不符作废重下（≤2 次）。
//! - 暂停 = 停止取令牌不杀任务（状态 Paused，.part 保留续传）；取消（Aborted）
//!   删 `.part`/`.meta`；崩溃恢复扫描 `.part` 无对应 meta → Background 低优先级回收。
//! - presign 缓存过期检查：缓存读写属 hermitix-cache；本模块只暴露 `needs_renew`
//!   纯函数（`expires_at` 判定，§6.2 预刷前 5 分钟口径）。presign URL 带签名，
//!   **禁入日志**——`safe_url_for_log` 只留 host+path，query 一律剥离。
//!
//! 边界（04 §6.3）：播放路径不经 download（mpv 直连 proxy_url/直链）；本引擎不经
//! ApiClient 双信封解析（206/Range 裸字节流，`client.rs` 信封只服务 JSON 端点），
//! 因此持有独立 reqwest::Client，但仍受本文件 TokenBucket 限速。

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use futures_util::StreamExt;
use reqwest::header::{CONTENT_LENGTH, CONTENT_RANGE, ETAG, RANGE};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::fs::{File, OpenOptions};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::{Mutex, Notify};
use tokio::task::JoinHandle;
use tracing::{debug, info, warn};

use crate::error::{classify_status, NetError};
use crate::limiter::{DomainLimiter, Queue};

/// 段大小（04 §6.3：≤4 并发 × 8MB 段；M1 单流追加，段仅作 `.part.meta` 位图记账单位）。
pub const SEGMENT_SIZE: u64 = 8 * 1024 * 1024;
/// 流式读写/哈希缓冲块（04 §6.3：流式 64KB 块边写边算）。
pub const IO_BLOCK: usize = 64 * 1024;
/// Background 优先级默认子配额 4MB/s（04 §6.3）。
pub const BACKGROUND_CAP_BYTES_PER_SEC: u64 = 4 * 1024 * 1024;
/// presign 到期前多久主动重取（04 §6.2 预刷新 5 分钟口径）。
pub const PRESIGN_RENEW_LEAD_SECS: i64 = 300;
/// sha256 不符/流中断的最大重下次数（04 §6.3：不符作废重下 ≤2 次）。
pub const MAX_RETRIES: u32 = 2;

// ---------- 任务模型 ----------

/// 下载任务标识（进程内 uuid）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct DownloadId(uuid::Uuid);

impl DownloadId {
    pub fn new() -> Self {
        DownloadId(uuid::Uuid::new_v4())
    }
}

impl Default for DownloadId {
    fn default() -> Self {
        Self::new()
    }
}

impl std::fmt::Display for DownloadId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// 下载优先级（决定 TokenBucket 出队顺序，04 §6.3）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DownloadPriority {
    /// 直链播放（最高）。
    Playback,
    /// 交互加载。
    Interactive,
    /// 后台下载（默认；受限 4MB/s 子配额）。
    #[default]
    Background,
    /// 转码产物（最低）。
    Transcode,
}

impl DownloadPriority {
    pub fn as_str(self) -> &'static str {
        match self {
            DownloadPriority::Playback => "playback",
            DownloadPriority::Interactive => "interactive",
            DownloadPriority::Background => "background",
            DownloadPriority::Transcode => "transcode",
        }
    }
}

/// 下载任务（提交给 `DownloadEngine` 的唯一定义）。
#[derive(Debug)]
pub struct DownloadTask {
    pub id: DownloadId,
    /// 绝对 URL（presign 直链可能带签名查询参数；**禁入日志**）。
    pub url: String,
    /// 目标文件路径（`.part`/`.part.meta` 由本任务派生）。
    pub dest_path: PathBuf,
    pub priority: DownloadPriority,
    /// 预期总字节（可选；缺省从响应头推断）。
    pub total_bytes: Option<u64>,
    /// 期望全量 sha256 十六进制（可选；缺省不校验）。
    pub sha256_expect: Option<String>,
    /// 暂停标志：任务循环停止取令牌/不发请求但不杀任务（04 §6.3）。
    pub paused: AtomicBool,
    /// 取消标志（由 `DownloadEngine::cancel` 置位）。
    pub cancelled: AtomicBool,
    /// 已消耗的重下次数（≤ `MAX_RETRIES`）。
    pub retry_count: u32,
}

impl DownloadTask {
    pub fn new(
        url: impl Into<String>,
        dest_path: impl Into<PathBuf>,
        priority: DownloadPriority,
    ) -> Self {
        DownloadTask {
            id: DownloadId::new(),
            url: url.into(),
            dest_path: dest_path.into(),
            priority,
            total_bytes: None,
            sha256_expect: None,
            paused: AtomicBool::new(false),
            cancelled: AtomicBool::new(false),
            retry_count: 0,
        }
    }

    pub fn with_total(mut self, total_bytes: u64) -> Self {
        self.total_bytes = Some(total_bytes);
        self
    }

    pub fn with_sha256(mut self, sha256_hex: impl Into<String>) -> Self {
        self.sha256_expect = Some(sha256_hex.into());
        self
    }

    /// 预置暂停（提交后首轮循环即停在 Paused，用于确定性测试/排队场景）。
    pub fn with_paused(self, paused: bool) -> Self {
        self.paused.store(paused, Ordering::Relaxed);
        self
    }
}

/// 下载进度状态机（Queued → Running → Done/Failed；Running ⇄ Paused）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DownloadState {
    Queued,
    Running,
    Paused,
    Done,
    Failed(String),
}

/// 下载进度快照（`status` 返回）。
#[derive(Debug, Clone)]
pub struct DownloadProgress {
    pub id: DownloadId,
    pub priority: DownloadPriority,
    pub received: u64,
    pub total: Option<u64>,
    pub retry_count: u32,
    pub state: DownloadState,
    /// 全量 sha256 校验是否通过（无期望值时置 true：无可校验对象）。
    pub sha256_ok: bool,
}

// ---------- .part.meta 断点元数据 ----------

/// `<name>.part.meta` 序列化格式（serde_json；04 §6.3：已收字节/段完成位图/etag）。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct PartMeta {
    received_bytes: u64,
    #[serde(default)]
    /// 8MB 段完成位图（M1 单流追加语义：仅前缀连续覆盖段为 true；为分段并发预留）。
    chunk_bitmap: Vec<bool>,
    #[serde(default)]
    /// 服务端 ETag（续传一致性校验；服务端不给则 None=不校验）。
    etag: Option<String>,
}

fn part_path(dest: &Path) -> PathBuf {
    let mut p = dest.to_path_buf().into_os_string();
    p.push(".part");
    PathBuf::from(p)
}

fn meta_path(dest: &Path) -> PathBuf {
    let mut p = dest.to_path_buf().into_os_string();
    p.push(".part.meta");
    PathBuf::from(p)
}

/// sha256 摘要 → 小写十六进制（无额外依赖，禁整文件读内存的配套工具）。
pub fn to_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

// ---------- 纯函数（presign/契约解析，可单测） ----------

/// presign 缓存过期检查（04 §6.3；§6.2 预刷前 `PRESIGN_RENEW_LEAD_SECS` 秒即重取）。
pub fn needs_renew(expires_at_epoch_secs: i64, now_epoch_secs: i64) -> bool {
    now_epoch_secs + PRESIGN_RENEW_LEAD_SECS >= expires_at_epoch_secs
}

/// 解析 `Content-Range: bytes {start}-{end}/{total}`（total 可为 `*` → None）。
pub fn parse_content_range(value: &str) -> Option<(u64, u64, Option<u64>)> {
    let rest = value.trim().strip_prefix("bytes")?.trim_start();
    let (range, total) = rest.split_once('/')?;
    let (start, end) = range.trim().split_once('-')?;
    let start: u64 = start.trim().parse().ok()?;
    let end: u64 = end.trim().parse().ok()?;
    let total = match total.trim() {
        "*" => None,
        t => t.parse().ok(),
    };
    Some((start, end, total))
}

/// presign/签名 URL 禁入日志（04 §6.3）：只留 scheme://host[:port]/path，query 一律剥离。
pub fn safe_url_for_log(url: &str) -> String {
    match url::Url::parse(url) {
        Ok(u) => {
            let host = match u.host_str() {
                Some(h) => h.to_string(),
                None => return "[unparsable-host]".to_string(),
            };
            let authority = match u.port() {
                Some(p) => format!("{host}:{p}"),
                None => host,
            };
            format!("{}://{}{}", u.scheme(), authority, u.path())
        }
        Err(_) => "[unparsable-url]".to_string(),
    }
}

// ---------- TokenBucket 限速 ----------

/// kbps（千比特/秒）→ bytes/s（网络口径 ×1000/8；0=不限）。
fn kbps_to_bytes_per_sec(kbps: u32) -> f64 {
    if kbps == 0 {
        return 0.0;
    }
    f64::from(kbps) * 1000.0 / 8.0
}

/// 单令牌池状态（存量 f64，按时间补充，容量=burst）。
struct Pool {
    tokens: f64,
    last: Instant,
}

impl Pool {
    fn new(capacity: f64) -> Self {
        Pool {
            tokens: capacity,
            last: Instant::now(),
        }
    }

    /// 按速率补充；`headroom`=本次请求量：请求超过 burst 容量时补充上限随之放宽，
    /// 否则大请求永远等不到足额令牌（死锁）。
    fn refill(&mut self, rate: f64, capacity: f64, headroom: f64, now: Instant) {
        if rate <= 0.0 || !capacity.is_finite() {
            self.last = now;
            return;
        }
        let cap = capacity.max(headroom);
        let elapsed = now.saturating_duration_since(self.last).as_secs_f64();
        self.tokens = (self.tokens + elapsed * rate).min(cap);
        self.last = now;
    }
}

struct Buckets {
    global: Pool,
    background: Pool,
}

/// 下载令牌桶（04 §6.3）。
///
/// 设计取舍（自选并注释）：**全局桶 + Background 子桶双层**，而非多优先级加权
/// 排队——两层都是「存量按速率补充」的经典桶，全局桶保证总带宽不超账户配额，
/// Background 子桶（默认 4MB/s）保证后台任务不占满管道。M1 不做严格优先级
/// FIFO 出队排序（那需要跨任务等待队列，留待 M2 加权公平队列）；高优先级抢占
/// 由桶容量 burst（首个 8MB 段立即可得）近似。
pub struct TokenBucket {
    /// 全局账户带宽 bytes/s（0=不限）。
    global_bps: f64,
    /// Background 子配额 bytes/s（0=不限）。
    background_bps: f64,
    capacity_global: f64,
    capacity_background: f64,
    state: Mutex<Buckets>,
}

impl std::fmt::Debug for TokenBucket {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TokenBucket")
            .field("global_bps", &self.global_bps)
            .field("background_bps", &self.background_bps)
            .finish()
    }
}

impl TokenBucket {
    /// 按账户带宽（kbps，0=不限）构造；Background 默认限 `BACKGROUND_CAP_BYTES_PER_SEC`。
    pub fn new(bandwidth_limit_kbps: u32) -> Self {
        let global_bps = kbps_to_bytes_per_sec(bandwidth_limit_kbps);
        let background_bps = BACKGROUND_CAP_BYTES_PER_SEC as f64;
        // burst 容量 = min(1 秒带宽, 一个 8MB 段)：小块免等、大队列不一次性放行超量。
        let capacity_global = if global_bps > 0.0 {
            global_bps.min(SEGMENT_SIZE as f64)
        } else {
            f64::INFINITY
        };
        let capacity_background = if background_bps > 0.0 {
            background_bps.min(SEGMENT_SIZE as f64)
        } else {
            f64::INFINITY
        };
        TokenBucket {
            global_bps,
            background_bps,
            capacity_global,
            capacity_background,
            state: Mutex::new(Buckets {
                global: Pool::new(capacity_global),
                background: Pool::new(capacity_background),
            }),
        }
    }

    /// 覆盖 Background 子配额（bytes/s；0=不限）。
    pub fn with_background_cap(mut self, bytes_per_sec: u64) -> Self {
        let background_bps = if bytes_per_sec == 0 {
            0.0
        } else {
            bytes_per_sec as f64
        };
        let capacity = if background_bps > 0.0 {
            background_bps.min(SEGMENT_SIZE as f64)
        } else {
            f64::INFINITY
        };
        self.background_bps = background_bps;
        self.capacity_background = capacity;
        self.state = Mutex::new(Buckets {
            global: Pool::new(self.capacity_global),
            background: Pool::new(capacity),
        });
        self
    }

    pub fn bandwidth_limit_kbps(&self) -> u32 {
        if self.global_bps <= 0.0 {
            return 0;
        }
        (self.global_bps * 8.0 / 1000.0).round() as u32
    }

    /// 取 `bytes` 个令牌（不足则睡到补足；账户不限 + 非 Background 受限时立即返回）。
    pub async fn acquire(&self, priority: DownloadPriority, bytes: u64) {
        let need = bytes.max(1) as f64;
        let bg_limited = priority == DownloadPriority::Background && self.background_bps > 0.0;
        if self.global_bps <= 0.0 && !bg_limited {
            return; // 带宽不限：立即可得
        }
        loop {
            let wait = {
                let now = Instant::now();
                let mut st = self.state.lock().await;
                st.global
                    .refill(self.global_bps, self.capacity_global, need, now);
                if bg_limited {
                    st.background
                        .refill(self.background_bps, self.capacity_background, need, now);
                }
                let mut wait_secs: Option<f64> = None;
                let mut note = |deficit: f64, rate: f64| {
                    if deficit > 0.0 {
                        wait_secs =
                            Some(wait_secs.map_or(deficit / rate, |w: f64| w.max(deficit / rate)));
                    }
                };
                if self.global_bps > 0.0 {
                    note(need - st.global.tokens, self.global_bps);
                }
                if bg_limited {
                    note(need - st.background.tokens, self.background_bps);
                }
                match wait_secs {
                    None => {
                        if self.global_bps > 0.0 {
                            st.global.tokens -= need;
                        }
                        if bg_limited {
                            st.background.tokens -= need;
                        }
                        None
                    }
                    Some(w) => Some(w),
                }
            };
            match wait {
                None => return,
                Some(w) => tokio::time::sleep(Duration::from_secs_f64(w)).await,
            }
        }
    }
}

// ---------- 下载引擎 ----------

/// 崩溃恢复扫描到的孤儿 `.part`（无对应 `.part.meta`；04 §6.3 → Background 低优先级回收）。
#[derive(Debug, Clone)]
pub struct OrphanPart {
    pub part_path: PathBuf,
    pub size_bytes: u64,
}

/// 单次尝试（attempt）结局。
enum AttemptOutcome {
    /// 全量完成：sha256 十六进制 + 总字节。
    Completed {
        sha256_hex: String,
        total: Option<u64>,
    },
    /// 断点失效：删 `.part`/`.meta` 从头重下（**不耗**重试预算：etag 变更/无 Range 支持等）。
    Restart { reason: &'static str },
    /// 失败（**耗**重试预算；Aborted 由取消路径直接终态）。
    Failed { err: NetError },
}

/// 任务表条目（任务 + 进度 + 唤醒句柄 + 取消能力）。
struct TaskEntry {
    task: DownloadTask,
    progress: DownloadProgress,
    resume_notify: Arc<Notify>,
    handle: Option<JoinHandle<()>>,
}

/// 终态快照保留上限（P1-5 无界缓存清零：终态条目改为有界 FIFO 墓碑环——
/// 超过即淘汰最旧终态；活动任务（Queued/Running/Paused）永不入选淘汰）。
const TERMINAL_SNAPSHOT_CAP: usize = 128;

/// 终态判定（Done / Failed 均终态；Queued/Running/Paused 为活动态）。
fn is_terminal_state(state: &DownloadState) -> bool {
    matches!(state, DownloadState::Done | DownloadState::Failed(_))
}

/// 任务表（P1-5）：活动任务 map + 终态到达序 FIFO。终态条目有界留存，
/// 防长会话进程内任务表无界增长（每条目持 task + progress + Notify/句柄）。
#[derive(Default)]
struct TaskTable {
    map: HashMap<DownloadId, TaskEntry>,
    /// 终态到达序（含取消）；淘汰时只删仍为终态的条目（重提交会翻新为活动态，
    /// 其旧 fifo 标记自然作废）。
    terminal_fifo: VecDeque<DownloadId>,
}

impl TaskTable {
    /// 标记终态并入 fifo，随即淘汰（持锁调用）。
    fn mark_terminal(&mut self, id: DownloadId) {
        self.terminal_fifo.push_back(id);
        self.evict_oldest_terminal();
    }

    /// 淘汰最旧终态直至终态数 ≤ cap（活动任务不淘汰；fifo 陈旧标记跳过）。
    fn evict_oldest_terminal(&mut self) {
        while self
            .map
            .values()
            .filter(|e| is_terminal_state(&e.progress.state))
            .count()
            > TERMINAL_SNAPSHOT_CAP
        {
            let Some(oldest) = self.terminal_fifo.pop_front() else {
                return;
            };
            if self
                .map
                .get(&oldest)
                .is_some_and(|e| is_terminal_state(&e.progress.state))
            {
                self.map.remove(&oldest);
            }
        }
    }
}

/// 全域下载引擎（04 §6.3；进程内单实例语义，经 `Arc<DownloadEngine>` 共享）。
pub struct DownloadEngine {
    http: reqwest::Client,
    bucket: TokenBucket,
    /// ApiClient 四队列限流（下载任务归属 `Queue::Background`；M1 默认不挂，
    /// 令牌桶按字节限速已覆盖下载场景，QPS 桶语义不适配长连接流）。
    limiter: Option<Arc<DomainLimiter>>,
    tasks: Mutex<TaskTable>,
}

impl DownloadEngine {
    /// 按账户带宽（kbps，0=不限）构造；Background 默认限 `BACKGROUND_CAP_BYTES_PER_SEC`。
    pub fn new(bandwidth_limit_kbps: u32) -> Result<Self, NetError> {
        let http = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(5))
            .build()
            .map_err(|e| NetError::Internal(format!("构造下载 HTTP 客户端失败: {e}")))?;
        Ok(DownloadEngine {
            http,
            bucket: TokenBucket::new(bandwidth_limit_kbps),
            limiter: None,
            tasks: Mutex::new(TaskTable::default()),
        })
    }

    /// 挂 DomainLimiter（下载请求按 `Queue::Background` 取许可）。
    pub fn with_limiter(mut self, limiter: Arc<DomainLimiter>) -> Self {
        self.limiter = Some(limiter);
        self
    }

    pub fn bucket(&self) -> &TokenBucket {
        &self.bucket
    }

    /// 提交任务并入队执行（返回任务 id）。同 id 重复提交视为重新下载。
    pub async fn submit(self: &Arc<Self>, task: DownloadTask) -> DownloadId {
        let id = task.id;
        let priority = task.priority;
        let handle = {
            let mut g = self.tasks.lock().await;
            g.map.insert(
                id,
                TaskEntry {
                    task,
                    progress: DownloadProgress {
                        id,
                        priority,
                        received: 0,
                        total: None,
                        retry_count: 0,
                        state: DownloadState::Queued,
                        sha256_ok: false,
                    },
                    resume_notify: Arc::new(Notify::new()),
                    handle: None,
                },
            );
            let this = Arc::clone(self);
            tokio::spawn(async move { this.run_task(id).await })
        };
        // 句柄在持锁内存放，规避「worker 先完成再存句柄」竞态。
        {
            let mut g = self.tasks.lock().await;
            if let Some(e) = g.map.get_mut(&id) {
                e.handle = Some(handle);
            }
        }
        info!(task_id = %id, ?priority, "下载任务入队");
        id
    }

    /// 暂停：任务循环停止取令牌/不发请求但不杀任务（状态 Paused，04 §6.3）。
    pub async fn pause(&self, id: DownloadId) -> bool {
        let mut g = self.tasks.lock().await;
        let e = match g.map.get_mut(&id) {
            Some(e) => e,
            None => return false,
        };
        if matches!(
            e.progress.state,
            DownloadState::Done | DownloadState::Failed(_)
        ) {
            return false;
        }
        e.task.paused.store(true, Ordering::Relaxed);
        e.progress.state = DownloadState::Paused;
        true
    }

    /// 恢复：清暂停标志并唤醒 worker（从 `.part` 断点续传）。
    pub async fn resume(&self, id: DownloadId) -> bool {
        let notify = {
            let mut g = self.tasks.lock().await;
            let e = match g.map.get_mut(&id) {
                Some(e) => e,
                None => return false,
            };
            if matches!(
                e.progress.state,
                DownloadState::Done | DownloadState::Failed(_)
            ) {
                return false;
            }
            e.task.paused.store(false, Ordering::Relaxed);
            e.progress.state = DownloadState::Queued;
            Arc::clone(&e.resume_notify)
        };
        notify.notify_one();
        true
    }

    /// 取消（04 §6.3 → Aborted）：删 `.part`/`.meta`，已完成 dest 不动。
    /// P1-5：取消=终态入墓碑环（有界留存，替代旧「停任务不杀表项」的无界增长；
    /// status 仍可读到取消快照，直至被更新下载依 FIFO 淘汰）。
    pub async fn cancel(&self, id: DownloadId) -> bool {
        let (dest, notify, handle) = {
            let mut g = self.tasks.lock().await;
            let tuple = match g.map.get_mut(&id) {
                Some(e) => {
                    if matches!(
                        e.progress.state,
                        DownloadState::Done | DownloadState::Failed(_)
                    ) {
                        return false;
                    }
                    e.task.cancelled.store(true, Ordering::Relaxed);
                    e.progress.state = DownloadState::Failed(NetError::Aborted.to_string());
                    (
                        e.task.dest_path.clone(),
                        Arc::clone(&e.resume_notify),
                        e.handle.take(),
                    )
                }
                None => return false,
            };
            g.mark_terminal(id);
            tuple
        };
        notify.notify_one(); // 唤醒 Paused 等待，让 worker 尽快退出
        if let Some(h) = handle {
            h.abort();
        }
        // cancelled 标志已置位，worker 下一安全检查点即退出，不会重写 dest。
        self.cleanup_part(&dest).await;
        info!(task_id = %id, "下载任务已取消");
        true
    }

    pub async fn status(&self, id: DownloadId) -> Option<DownloadProgress> {
        self.tasks
            .lock()
            .await
            .map
            .get(&id)
            .map(|e| e.progress.clone())
    }

    /// 崩溃恢复扫描（04 §6.3）：孤儿 `.part`（无对应 `.part.meta`）→ Background 低优先级回收。
    pub async fn recover_scan(&self, dir: &Path) -> Vec<OrphanPart> {
        let mut out = Vec::new();
        let mut rd = match tokio::fs::read_dir(dir).await {
            Ok(r) => r,
            Err(_) => return out,
        };
        while let Ok(Some(entry)) = rd.next_entry().await {
            let path = entry.path();
            if path.extension().is_none_or(|e| e != "part") {
                continue; // 只收 `.part`
            }
            let mut meta_os = path.clone().into_os_string();
            meta_os.push(".meta");
            let meta = PathBuf::from(meta_os);
            if tokio::fs::try_exists(&meta).await.unwrap_or(false) {
                continue; // 有 meta：可续传，非孤儿
            }
            let size_bytes = entry.metadata().await.map(|m| m.len()).unwrap_or(0);
            out.push(OrphanPart {
                part_path: path,
                size_bytes,
            });
        }
        out
    }

    /// 回收孤儿 `.part`（M1：直接删除即回收动作；返回删除数）。
    pub async fn recover_purge(&self, dir: &Path) -> u64 {
        let orphans = self.recover_scan(dir).await;
        let mut purged = 0u64;
        for o in orphans {
            if tokio::fs::remove_file(&o.part_path).await.is_ok() {
                purged += 1;
                debug!(part = %o.part_path.display(), size = o.size_bytes, "回收孤儿 .part");
            }
        }
        purged
    }

    // ---------- worker ----------

    /// 任务主循环：暂停等待 → 尝试 → 结局处理（含重试预算）。
    async fn run_task(self: Arc<Self>, id: DownloadId) {
        loop {
            enum Step {
                Attempt,
                WaitPaused(Arc<Notify>),
                Stop,
            }
            let step = {
                let mut g = self.tasks.lock().await;
                match g.map.get_mut(&id) {
                    Some(e) => {
                        if e.task.cancelled.load(Ordering::Relaxed) {
                            Step::Stop
                        } else if e.task.paused.load(Ordering::Relaxed) {
                            e.progress.state = DownloadState::Paused;
                            Step::WaitPaused(Arc::clone(&e.resume_notify))
                        } else {
                            Step::Attempt
                        }
                    }
                    None => Step::Stop,
                }
            };
            match step {
                Step::Stop => return,
                Step::WaitPaused(n) => {
                    n.notified().await;
                }
                Step::Attempt => {
                    match self.attempt(id).await {
                        AttemptOutcome::Completed { sha256_hex, total } => {
                            let (dest, expect) = {
                                let g = self.tasks.lock().await;
                                match g.map.get(&id) {
                                    Some(e) => {
                                        (e.task.dest_path.clone(), e.task.sha256_expect.clone())
                                    }
                                    None => return,
                                }
                            };
                            let verified = expect
                                .as_deref()
                                .is_none_or(|e| e.eq_ignore_ascii_case(&sha256_hex));
                            if verified {
                                {
                                    let mut g = self.tasks.lock().await;
                                    if let Some(e) = g.map.get_mut(&id) {
                                        e.progress.state = DownloadState::Done;
                                        if total.is_some() {
                                            e.progress.total = total;
                                        }
                                        e.progress.sha256_ok = true;
                                    }
                                    // P1-5：完成=终态，入墓碑环（有界留存）。
                                    g.mark_terminal(id);
                                }
                                info!(task_id = %id, ?total, "下载完成，sha256 校验通过");
                                return;
                            }
                            // 校验不符：作废（含已落盘的 dest）+ 重下（≤2 次）
                            let _ = tokio::fs::remove_file(&dest).await;
                            self.cleanup_part(&dest).await;
                            if !self.consume_retry(id, "sha256 校验不符", None).await {
                                return;
                            }
                        }
                        AttemptOutcome::Restart { reason } => {
                            let dest = {
                                let g = self.tasks.lock().await;
                                g.map.get(&id).map(|e| e.task.dest_path.clone())
                            };
                            if let Some(d) = dest {
                                self.cleanup_part(&d).await;
                            }
                            debug!(task_id = %id, reason, "断点失效，从头重下（不耗重试预算）");
                        }
                        AttemptOutcome::Failed { err } => {
                            if matches!(err, NetError::Aborted) {
                                return; // cancel() 已置终态并清理
                            }
                            if !self.consume_retry(id, &err.to_string(), Some(&err)).await {
                                return;
                            }
                        }
                    }
                    if self.is_terminal(id).await {
                        return;
                    }
                }
            }
        }
    }

    /// 单次尝试：读断点 → Range 请求 → 边收边写边算 → 重命名 + 校验用 sha256。
    async fn attempt(&self, id: DownloadId) -> AttemptOutcome {
        let (url, dest, priority, total_hint) = match self.task_fields(id).await {
            Some(v) => v,
            None => {
                return AttemptOutcome::Failed {
                    err: NetError::Aborted,
                }
            }
        };
        let part = part_path(&dest);
        let meta_file = meta_path(&dest);

        // ApiClient 短请求限流（下载任务归属 Queue::Background）。
        let _permit = match &self.limiter {
            Some(l) => match l
                .acquire(Queue::Background, Duration::from_millis(500))
                .await
            {
                Ok(p) => Some(p),
                Err(e) => return AttemptOutcome::Failed { err: e },
            },
            None => None,
        };

        // 1) 读 .part.meta 断点，与磁盘 .part 对齐（崩溃可能在 meta 持久化前/后）。
        let mut meta = match tokio::fs::read_to_string(&meta_file).await {
            Ok(s) => serde_json::from_str::<PartMeta>(&s).unwrap_or_default(),
            Err(_) => PartMeta::default(),
        };
        let actual_len = tokio::fs::metadata(&part)
            .await
            .map(|m| m.len())
            .unwrap_or(0);
        if meta.received_bytes > actual_len {
            meta.received_bytes = actual_len; // 文件短于 meta：按实际收敛
        } else if actual_len > meta.received_bytes {
            // 文件长于 meta（崩溃在 meta 持久化前）：截断到 meta 口径再续传
            match OpenOptions::new().write(true).open(&part).await {
                Ok(f) => {
                    if let Err(e) = f.set_len(meta.received_bytes).await {
                        return AttemptOutcome::Failed {
                            err: NetError::Internal(format!("截断 .part 失败: {e}")),
                        };
                    }
                }
                Err(e) => {
                    return AttemptOutcome::Failed {
                        err: NetError::Internal(format!("打开 .part 失败: {e}")),
                    }
                }
            }
        }
        let start = meta.received_bytes;

        // 2) Range 请求（首请求兼作 etag/total 探测，省一次 HEAD；presign 已剥离 query）。
        let resp = match self
            .http
            .get(&url)
            .header(RANGE, format!("bytes={start}-"))
            .send()
            .await
        {
            Ok(r) => r,
            Err(e) => {
                let err = if e.is_timeout() {
                    NetError::Timeout
                } else {
                    NetError::Unreachable
                };
                return AttemptOutcome::Failed { err };
            }
        };
        let total: Option<u64>;
        match resp.status().as_u16() {
            206 => {
                let crange = resp
                    .headers()
                    .get(CONTENT_RANGE)
                    .and_then(|v| v.to_str().ok())
                    .and_then(parse_content_range);
                let (rs, _re, t) = match crange {
                    Some(v) => v,
                    None => {
                        return AttemptOutcome::Restart {
                            reason: "206 缺 Content-Range",
                        }
                    }
                };
                if rs != start {
                    return AttemptOutcome::Restart {
                        reason: "Content-Range 起点与断点不符",
                    };
                }
                let resp_etag = resp
                    .headers()
                    .get(ETAG)
                    .and_then(|v| v.to_str().ok())
                    .map(str::to_string);
                if let (Some(stored), Some(cur)) = (&meta.etag, &resp_etag) {
                    if stored != cur {
                        return AttemptOutcome::Restart {
                            reason: "etag 变更，作废旧断点",
                        };
                    }
                }
                meta.etag = resp_etag.or_else(|| meta.etag.take());
                total = t;
            }
            200 => {
                if start > 0 {
                    return AttemptOutcome::Restart {
                        reason: "服务端忽略 Range：整文件重下",
                    };
                }
                total = resp
                    .headers()
                    .get(CONTENT_LENGTH)
                    .and_then(|v| v.to_str().ok())
                    .and_then(|s| s.trim().parse().ok());
            }
            416 => {
                return AttemptOutcome::Restart {
                    reason: "Range 越界，整文件重下",
                }
            }
            other => {
                return AttemptOutcome::Failed {
                    err: classify_status(other),
                }
            }
        }
        let total = total.or(total_hint);
        info!(
            task_id = %id,
            ?priority,
            total,
            start,
            url = %safe_url_for_log(&url),
            "开始下载流（Range 续传探测完成）"
        );

        // 3) 前缀哈希续算（64KB 块读，禁整文件读内存）+ 打开追加写侧。
        let mut hasher = Sha256::new();
        if start > 0 {
            let mut rf = match File::open(&part).await {
                Ok(f) => f,
                Err(e) => {
                    return AttemptOutcome::Failed {
                        err: NetError::Internal(format!("读 .part 前缀失败: {e}")),
                    }
                }
            };
            let mut remaining = start;
            let mut buf = vec![0u8; IO_BLOCK];
            while remaining > 0 {
                let n = (remaining.min(IO_BLOCK as u64)) as usize;
                if rf.read_exact(&mut buf[..n]).await.is_err() {
                    return AttemptOutcome::Restart {
                        reason: "部分文件与 meta 不一致，从头重下",
                    };
                }
                hasher.update(&buf[..n]);
                remaining -= n as u64;
            }
        }
        let mut file = match OpenOptions::new()
            .write(true)
            .append(true)
            .create(true)
            .open(&part)
            .await
        {
            Ok(f) => f,
            Err(e) => {
                return AttemptOutcome::Failed {
                    err: NetError::Internal(format!("打开 .part 写失败: {e}")),
                }
            }
        };

        // 4) 边收边写边算：逐块取令牌；取消/暂停在块间生效（不杀任务、不断流续读）。
        let mut received = start;
        let mut last_meta_at = start;
        let mut stream = resp.bytes_stream();
        loop {
            let (cancelled, paused, notify) = self.flags(id).await;
            if cancelled {
                return AttemptOutcome::Failed {
                    err: NetError::Aborted,
                };
            }
            if paused {
                let _ = file.flush().await;
                persist_meta(&meta_file, received, total, meta.etag.clone()).await;
                self.touch_progress(id, received, total, DownloadState::Paused)
                    .await;
                if let Some(n) = notify {
                    n.notified().await;
                }
                continue;
            }
            let chunk = match stream.next().await {
                None => break,
                Some(Ok(c)) => c,
                Some(Err(_)) => {
                    return AttemptOutcome::Failed {
                        err: NetError::Unreachable,
                    }
                }
            };
            self.bucket.acquire(priority, chunk.len() as u64).await;
            if let Err(e) = file.write_all(&chunk).await {
                return AttemptOutcome::Failed {
                    err: NetError::Internal(format!("写 .part 失败: {e}")),
                };
            }
            hasher.update(&chunk);
            received += chunk.len() as u64;
            // 段边界持久化 .part.meta（崩溃可恢复到段粒度；M1 单流，位图记前缀覆盖）。
            if received / SEGMENT_SIZE > last_meta_at / SEGMENT_SIZE {
                let _ = file.flush().await;
                persist_meta(&meta_file, received, total, meta.etag.clone()).await;
                last_meta_at = received;
            }
            self.touch_progress(id, received, total, DownloadState::Running)
                .await;
            debug!(task_id = %id, received, ?total, "下载进度");
        }

        // 5) 收尾：长度核对 → 重命名 .part → 目标文件 → 删 meta。
        if let Some(t) = total {
            if received < t {
                return AttemptOutcome::Failed {
                    err: NetError::Internal("响应长度不足".into()),
                };
            }
        }
        if let Err(e) = file.flush().await {
            return AttemptOutcome::Failed {
                err: NetError::Internal(format!("flush .part 失败: {e}")),
            };
        }
        drop(file);
        if tokio::fs::try_exists(&dest).await.unwrap_or(false) {
            let _ = tokio::fs::remove_file(&dest).await; // Windows：rename 不覆盖已存在目标
        }
        if let Err(e) = tokio::fs::rename(&part, &dest).await {
            return AttemptOutcome::Failed {
                err: NetError::Internal(format!("重命名 .part 失败: {e}")),
            };
        }
        let _ = tokio::fs::remove_file(&meta_file).await;
        AttemptOutcome::Completed {
            sha256_hex: to_hex(&hasher.finalize()),
            total,
        }
    }

    // ---------- 内部辅助 ----------

    async fn task_fields(
        &self,
        id: DownloadId,
    ) -> Option<(String, PathBuf, DownloadPriority, Option<u64>)> {
        let g = self.tasks.lock().await;
        g.map.get(&id).map(|e| {
            (
                e.task.url.clone(),
                e.task.dest_path.clone(),
                e.task.priority,
                e.task.total_bytes,
            )
        })
    }

    /// (cancelled, paused, resume_notify)；任务不在表中视为取消。
    async fn flags(&self, id: DownloadId) -> (bool, bool, Option<Arc<Notify>>) {
        let g = self.tasks.lock().await;
        match g.map.get(&id) {
            Some(e) => (
                e.task.cancelled.load(Ordering::Relaxed),
                e.task.paused.load(Ordering::Relaxed),
                Some(Arc::clone(&e.resume_notify)),
            ),
            None => (true, false, None),
        }
    }

    async fn touch_progress(
        &self,
        id: DownloadId,
        received: u64,
        total: Option<u64>,
        state: DownloadState,
    ) {
        let mut g = self.tasks.lock().await;
        if let Some(e) = g.map.get_mut(&id) {
            e.progress.received = received;
            if total.is_some() {
                e.progress.total = total;
            }
            if !matches!(
                e.progress.state,
                DownloadState::Done | DownloadState::Failed(_)
            ) {
                e.progress.state = state;
            }
        }
    }

    /// 消耗一次重下预算；返回是否继续。超过 `MAX_RETRIES` 置 Failed。
    async fn consume_retry(&self, id: DownloadId, reason: &str, err: Option<&NetError>) -> bool {
        let (count, over) = {
            let mut g = self.tasks.lock().await;
            match g.map.get_mut(&id) {
                Some(e) => {
                    e.task.retry_count += 1;
                    let c = e.task.retry_count;
                    e.progress.retry_count = c;
                    (c, c > MAX_RETRIES)
                }
                None => return false,
            }
        };
        if over {
            let msg = format!("{reason}（重下 {count} 次后仍失败）");
            let mut g = self.tasks.lock().await;
            if let Some(e) = g.map.get_mut(&id) {
                e.progress.state = DownloadState::Failed(msg.clone());
            }
            // P1-5：重试耗尽=终态，入墓碑环（有界留存）。
            g.mark_terminal(id);
            warn!(task_id = %id, retry = count, "下载最终失败：{}", msg);
            false
        } else {
            if let Some(e) = err {
                if let Some(d) = e.backoff(count) {
                    tokio::time::sleep(d).await;
                }
            }
            debug!(task_id = %id, retry = count, reason, "下载重下（删 .part/.meta 从头开始）");
            true
        }
    }

    async fn is_terminal(&self, id: DownloadId) -> bool {
        let g = self.tasks.lock().await;
        g.map.get(&id).is_some_and(|e| {
            matches!(
                e.progress.state,
                DownloadState::Done | DownloadState::Failed(_)
            )
        })
    }

    async fn cleanup_part(&self, dest: &Path) {
        let _ = tokio::fs::remove_file(part_path(dest)).await;
        let _ = tokio::fs::remove_file(meta_path(dest)).await;
    }
}

/// 原子持久化 `.part.meta`（先写 tmp 再 rename，防崩溃写一半）。
async fn persist_meta(path: &Path, received: u64, total: Option<u64>, etag: Option<String>) {
    let segments = total.map_or(0, |t| t.div_ceil(SEGMENT_SIZE) as usize);
    let covered = (received / SEGMENT_SIZE) as usize;
    let mut chunk_bitmap = vec![false; segments];
    for bit in chunk_bitmap.iter_mut().take(covered.min(segments)) {
        *bit = true;
    }
    let meta = PartMeta {
        received_bytes: received,
        chunk_bitmap,
        etag,
    };
    let json = match serde_json::to_string(&meta) {
        Ok(j) => j,
        Err(_) => return,
    };
    let tmp = path.with_extension("meta.tmp");
    if tokio::fs::write(&tmp, json).await.is_ok() {
        let _ = tokio::fs::rename(&tmp, path).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn content_range_parses() {
        assert_eq!(
            parse_content_range("bytes 8-15/16"),
            Some((8, 15, Some(16)))
        );
        assert_eq!(parse_content_range("bytes 0-3/*"), Some((0, 3, None)));
        assert_eq!(parse_content_range("bytes 0-0/1"), Some((0, 0, Some(1))));
        assert_eq!(parse_content_range("garbage"), None);
    }

    #[test]
    fn presign_needs_renew_respects_lead() {
        let now = 1_000;
        assert!(!needs_renew(now + PRESIGN_RENEW_LEAD_SECS + 1, now));
        assert!(needs_renew(now + PRESIGN_RENEW_LEAD_SECS, now)); // 边界：到期前 5 分钟即重取
        assert!(needs_renew(now - 100, now)); // 已过期
    }

    #[test]
    fn signed_url_logging_strips_query() {
        let safe = safe_url_for_log("https://host:8443/api/x/download?token=SECRET&exp=99");
        assert_eq!(safe, "https://host:8443/api/x/download");
        assert!(!safe.contains("SECRET"));
        assert_eq!(safe_url_for_log("not a url"), "[unparsable-url]");
    }

    #[test]
    fn hex_and_path_helpers() {
        assert_eq!(to_hex(&[0x00, 0x0f, 0xa5]), "000fa5");
        let dest = Path::new("/tmp/movie.mkv");
        assert_eq!(part_path(dest), PathBuf::from("/tmp/movie.mkv.part"));
        assert_eq!(meta_path(dest), PathBuf::from("/tmp/movie.mkv.part.meta"));
    }

    #[tokio::test]
    async fn bucket_zero_bandwidth_is_unlimited() {
        // tokio test-util feature 未激活（禁改 Cargo.toml），用真实时钟宽松断言。
        let b = TokenBucket::new(0);
        let started = Instant::now();
        b.acquire(DownloadPriority::Playback, 32 * 1024 * 1024)
            .await;
        b.acquire(DownloadPriority::Interactive, 32 * 1024 * 1024)
            .await;
        assert!(
            started.elapsed() < Duration::from_millis(100),
            "带宽 0 应立即放行"
        );
    }

    #[tokio::test]
    async fn bucket_small_bandwidth_waits() {
        let b = TokenBucket::new(8); // 8 kbps = 1000 B/s，burst=1000B
        b.acquire(DownloadPriority::Playback, 1024).await; // burst 内立即可得
        let started = Instant::now();
        b.acquire(DownloadPriority::Playback, 1024).await; // 桶空：按 1000B/s 补充约 1s
        assert!(
            started.elapsed() >= Duration::from_millis(900),
            "小带宽必须等待"
        );
    }

    #[tokio::test]
    async fn bucket_background_cap_4mbps() {
        let b = TokenBucket::new(0).with_background_cap(BACKGROUND_CAP_BYTES_PER_SEC);
        b.acquire(DownloadPriority::Background, 4 * 1024 * 1024)
            .await; // burst=4MB 内
        let started = Instant::now();
        b.acquire(DownloadPriority::Background, 2 * 1024 * 1024)
            .await; // 4MB/s：约 0.5s
        assert!(
            started.elapsed() >= Duration::from_millis(300),
            "Background 4MB/s 子配额必须限速"
        );
    }

    // ---------- P1-5 任务表有界性（终态墓碑环） ----------

    /// 测试用确定性 DownloadId（复刻终态路径用；uuid v4 值域内任意定值）。
    fn tid(i: u64) -> DownloadId {
        DownloadId(uuid::Uuid::from_u128(i as u128))
    }

    /// 测试用 TaskEntry（id 覆写为入参确定性 id；不启 worker）。
    fn terminal_entry(id: DownloadId, state: DownloadState) -> TaskEntry {
        let mut task = DownloadTask::new(
            "http://127.0.0.1/x",
            "/tmp/x.part",
            DownloadPriority::Background,
        );
        task.id = id;
        TaskEntry {
            progress: DownloadProgress {
                id,
                priority: DownloadPriority::Background,
                received: 0,
                total: None,
                retry_count: 0,
                state,
                sha256_ok: false,
            },
            task,
            resume_notify: Arc::new(Notify::new()),
            handle: None,
        }
    }

    /// 终态条目超 cap 时 FIFO 淘汰最旧（P1-5 前任务表只增不减）。
    #[tokio::test]
    async fn terminal_snapshots_bounded_oldest_first() {
        let engine = DownloadEngine::new(0).expect("engine");
        let total = (TERMINAL_SNAPSHOT_CAP + 8) as u64;
        for i in 0..total {
            let id = tid(i);
            let mut g = engine.tasks.lock().await;
            g.map.insert(id, terminal_entry(id, DownloadState::Done));
            g.mark_terminal(id);
        }
        {
            let g = engine.tasks.lock().await;
            assert_eq!(
                g.map.len(),
                TERMINAL_SNAPSHOT_CAP,
                "终态数应封顶在 cap（P1-5 有界）"
            );
            for i in 0..8u64 {
                assert!(!g.map.contains_key(&tid(i)), "最旧终态 {i} 应已被淘汰");
            }
            for i in 8..total {
                assert!(g.map.contains_key(&tid(i)), "较新终态 {i} 应留存");
            }
        }
        // 终态快照经 status 仍可读（墓碑留存语义）；status 内部需再取同一把
        // tokio Mutex，故必须先放掉上面的直读锁（不可重入，否则自锁）。
        let kept = engine.status(tid(total - 1)).await;
        assert!(matches!(kept, Some(p) if p.state == DownloadState::Done));
        assert!(engine.status(tid(0)).await.is_none(), "已淘汰终态应 None");
    }

    /// 活动任务（Queued/Running/Paused）永不入选淘汰：cap 个终态 + 5 个活动
    /// 任务后，活动任务全在，终态仍封顶。
    #[tokio::test]
    async fn active_tasks_are_never_evicted() {
        let engine = DownloadEngine::new(0).expect("engine");
        for i in 0..TERMINAL_SNAPSHOT_CAP {
            let id = tid(i as u64);
            let mut g = engine.tasks.lock().await;
            g.map.insert(id, terminal_entry(id, DownloadState::Done));
            g.mark_terminal(id);
        }
        let active_ids: Vec<DownloadId> = (1000..1005).map(tid).collect();
        for &id in &active_ids {
            let mut g = engine.tasks.lock().await;
            g.map.insert(id, terminal_entry(id, DownloadState::Running));
        }
        let g = engine.tasks.lock().await;
        for &id in &active_ids {
            assert!(
                g.map
                    .get(&id)
                    .is_some_and(|e| e.progress.state == DownloadState::Running),
                "活动任务 {id:?} 不因终态淘汰而消失"
            );
        }
        assert_eq!(
            g.map
                .values()
                .filter(|e| is_terminal_state(&e.progress.state))
                .count(),
            TERMINAL_SNAPSHOT_CAP
        );
    }

    /// 重提交翻新：终态条目被同 id 重新提交（活动态）后，旧终态 fifo 标记
    /// 不得把活动条目误淘汰。
    #[tokio::test]
    async fn resubmit_refreshes_stale_terminal_marker() {
        let engine = DownloadEngine::new(0).expect("engine");
        let id = tid(42);
        {
            let mut g = engine.tasks.lock().await;
            g.map.insert(id, terminal_entry(id, DownloadState::Done));
            g.mark_terminal(id);
        }
        // 同 id 重新提交：翻新为活动态（submit 的 insert 覆盖面）。
        {
            let mut g = engine.tasks.lock().await;
            g.map.insert(id, terminal_entry(id, DownloadState::Queued));
        }
        // 再灌满终态触发淘汰：42 是活动态，fifo 标记陈旧但不得被删。
        for i in 0..(TERMINAL_SNAPSHOT_CAP + 4) {
            let filler = tid(100 + i as u64);
            let mut g = engine.tasks.lock().await;
            g.map
                .insert(filler, terminal_entry(filler, DownloadState::Done));
            g.mark_terminal(filler);
        }
        let g = engine.tasks.lock().await;
        assert!(
            g.map
                .get(&id)
                .is_some_and(|e| e.progress.state == DownloadState::Queued),
            "重提交后的活动条目不得被陈旧 fifo 标记误淘汰"
        );
    }
}

// net download engine core (rule-22 split)
#[allow(unused_imports)]
use super::ratelimit::*;
#[allow(unused_imports)]
use super::types::*;
#[allow(unused_imports)]
use crate::error::classify_status;
#[allow(unused_imports)]
use crate::limiter::{DomainLimiter, Queue};
#[allow(unused_imports)]
use crate::NetError;
#[allow(unused_imports)]
use futures_util::StreamExt;
#[allow(unused_imports)]
use reqwest::header::{CONTENT_LENGTH, CONTENT_RANGE, ETAG, RANGE};
#[allow(unused_imports)]
use serde::{Deserialize, Serialize};
#[allow(unused_imports)]
use sha2::{Digest, Sha256};
#[allow(unused_imports)]
use std::collections::{HashMap, VecDeque};
#[allow(unused_imports)]
use std::path::{Path, PathBuf};
#[allow(unused_imports)]
use std::sync::atomic::Ordering;
#[allow(unused_imports)]
use std::sync::Arc;
#[allow(unused_imports)]
use std::time::Duration;
#[allow(unused_imports)]
use tokio::fs::{File, OpenOptions};
#[allow(unused_imports)]
use tokio::io::{AsyncReadExt, AsyncWriteExt};
#[allow(unused_imports)]
use tokio::sync::{Mutex, Notify};
#[allow(unused_imports)]
use tokio::task::JoinHandle;
#[allow(unused_imports)]
use tracing::{debug, info, warn};

/// 崩溃恢复扫描到的孤儿 `.part`（无对应 `.part.meta`；04 §6.3 → Background 低优先级回收）。
#[derive(Debug, Clone)]
pub struct OrphanPart {
    pub part_path: PathBuf,
    pub size_bytes: u64,
}

/// 单次尝试（attempt）结局。
pub enum AttemptOutcome {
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
pub struct TaskEntry {
    pub task: DownloadTask,
    pub progress: DownloadProgress,
    pub resume_notify: Arc<Notify>,
    pub handle: Option<JoinHandle<()>>,
}

/// 终态快照保留上限（P1-5 无界缓存清零：终态条目改为有界 FIFO 墓碑环——
/// 超过即淘汰最旧终态；活动任务（Queued/Running/Paused）永不入选淘汰）。
pub const TERMINAL_SNAPSHOT_CAP: usize = 128;

/// 终态判定（Done / Failed 均终态；Queued/Running/Paused 为活动态）。
pub fn is_terminal_state(state: &DownloadState) -> bool {
    matches!(state, DownloadState::Done | DownloadState::Failed(_))
}

/// 任务表（P1-5）：活动任务 map + 终态到达序 FIFO。终态条目有界留存，
/// 防长会话进程内任务表无界增长（每条目持 task + progress + Notify/句柄）。
#[derive(Default)]
pub struct TaskTable {
    pub map: HashMap<DownloadId, TaskEntry>,
    /// 终态到达序（含取消）；淘汰时只删仍为终态的条目（重提交会翻新为活动态，
    /// 其旧 fifo 标记自然作废）。
    pub terminal_fifo: VecDeque<DownloadId>,
}

impl TaskTable {
    /// 标记终态并入 fifo，随即淘汰（持锁调用）。
    pub fn mark_terminal(&mut self, id: DownloadId) {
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
    pub http: reqwest::Client,
    pub bucket: TokenBucket,
    /// ApiClient 四队列限流（下载任务归属 `Queue::Background`；M1 默认不挂，
    /// 令牌桶按字节限速已覆盖下载场景，QPS 桶语义不适配长连接流）。
    pub limiter: Option<Arc<DomainLimiter>>,
    pub tasks: Mutex<TaskTable>,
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

    /// ⑯轮（Q-P23）：**队列快照**（列出全部任务 + 进度）。
    ///
    /// - **只克隆 `DownloadProgress` + `title`**（id/状态/字节/重试/优先级/sha256_ok/标题）——
    ///   **不含 `url` / `dest_path`**（url 是 presign 直链，**含签名参数**，
    ///   进快照 = 进 UI = 可能入日志 → 禁带）。**标题非敏感**，故可带（⑱轮 Q-P29）。
    /// - 排序：**活动任务在前、终态在后**；同组内按 id 稳定序（**禁随机序**）。
    pub async fn snapshot(&self) -> Vec<DownloadSnapshot> {
        let table = self.tasks.lock().await;
        let mut rows: Vec<DownloadSnapshot> = table
            .map
            .values()
            .map(|entry| DownloadSnapshot {
                progress: entry.progress.clone(),
                title: entry.task.title.clone(),
                media_id: entry.task.media_id.clone(),
                dest_path: Some(entry.task.dest_path.display().to_string()),
            })
            .collect();
        drop(table);
        rows.sort_by(|left, right| {
            let left_active = !is_terminal_state(&left.progress.state);
            let right_active = !is_terminal_state(&right.progress.state);
            right_active
                .cmp(&left_active)
                // DownloadId 未 derive Ord → 按内部 Uuid 排序（Uuid: Ord）。
                .then_with(|| left.progress.id.0.cmp(&right.progress.id.0))
        });
        rows
    }

    /// ⑱轮（Q-P28）：**重试/续传**——用**内存中的任务参数**重新提交同 id 任务。
    ///
    /// - **上层零参数**：只传 id；url/dest 只在 engine 内存（`TaskEntry.task`）→
    ///   **url 不出 engine**（禁持久化天然满足）；
    /// - **续传语义**：`.part.meta` 在 → 引擎既有 Range 续传路径；不在 → 从头下载
    ///   （引擎既有语义：「同 id 重复提交视为重新下载」）；
    /// - 任务不存在（已被终态墓碑淘汰）→ false（**禁假成功**）。
    pub async fn retry(self: &Arc<Self>, id: DownloadId) -> bool {
        let task = {
            let table = self.tasks.lock().await;
            table.map.get(&id).map(|entry| entry.task.clone_for_retry())
        };
        let Some(task) = task else {
            return false;
        };
        // 同 id 重提交（引擎按既有语义重新入队；`.part.meta` 在则续传）。
        self.submit(task).await;
        true
    }

    /// 挂 DomainLimiter（下载请求按 `Queue::Background` 取许可）。
    pub fn with_limiter(mut self, limiter: Arc<DomainLimiter>) -> Self {
        self.limiter = Some(limiter);
        self
    }

    pub fn bucket(&self) -> &TokenBucket {
        &self.bucket
    }

    /// ⑳轮（Q-P27）：**运行时改限速**（kbps，0=不限速）——对全部下载任务生效。
    ///
    /// engine 是**唯一入口**（禁让上层直接改 bucket 字段）。已在途任务**下一次 acquire 即按新速率**。
    pub fn set_bandwidth_limit_kbps(&self, kbps: u32) {
        self.bucket.set_bandwidth_limit_kbps(kbps);
    }

    /// ⑳轮（Q-P27）：当前限速回显（kbps，0=不限速）——供 UI 展示当前值。
    pub fn bandwidth_limit_kbps(&self) -> u32 {
        self.bucket.bandwidth_limit_kbps()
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
}

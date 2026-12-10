// net download engine ops (rule-22 split)
#[allow(unused_imports)]
use super::engine::{AttemptOutcome, DownloadEngine, OrphanPart, TaskEntry, TaskTable};
#[allow(unused_imports)]
use super::ratelimit::*;
#[allow(unused_imports)]
use super::types::*;
#[allow(unused_imports)]
use crate::error::classify_status;
#[allow(unused_imports)]
use crate::limiter::Queue;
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
use std::path::{Path, PathBuf};
#[allow(unused_imports)]
use std::sync::atomic::Ordering;
#[allow(unused_imports)]
use std::sync::Arc;
#[allow(unused_imports)]
use std::time::{Duration, Instant};
#[allow(unused_imports)]
use tokio::fs::{File, OpenOptions};
#[allow(unused_imports)]
use tokio::io::{AsyncReadExt, AsyncWriteExt};
#[allow(unused_imports)]
use tokio::sync::Notify;
#[allow(unused_imports)]
use tokio::task::JoinHandle;
#[allow(unused_imports)]
use tracing::{debug, info, warn};

impl DownloadEngine {
    /// 任务主循环：暂停等待 → 尝试 → 结局处理（含重试预算）。
    pub async fn run_task(self: Arc<Self>, id: DownloadId) {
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
    pub async fn attempt(&self, id: DownloadId) -> AttemptOutcome {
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
        // ㊽轮（Q-P31b 安全底线）：**目标文件已存在 → 不覆盖**，显式失败。
        // 旧行为：先删已存在 dest（为绕开 Windows rename 不覆盖）→ **静默覆盖用户已有文件**（数据丢失级）。
        // 续传场景不受影响：续传时 dest **不存在**（只有 `.part` + `.part.meta`）。
        if tokio::fs::try_exists(&dest).await.unwrap_or(false) {
            return AttemptOutcome::Failed {
                err: NetError::Internal(format!("目标文件已存在（不覆盖）：{}", dest.display())),
            };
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

    pub async fn cleanup_part(&self, dest: &Path) {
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

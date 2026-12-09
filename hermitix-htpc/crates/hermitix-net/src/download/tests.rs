#![cfg(test)]
#[allow(unused_imports)]
use super::engine::*;
#[allow(unused_imports)]
use super::ops::*;
#[allow(unused_imports)]
use super::ratelimit::*;
#[allow(unused_imports)]
use super::types::*;
#[allow(unused_imports)]
use crate::error::NetError;
#[allow(unused_imports)]
use crate::limiter::Queue;
#[allow(unused_imports)]
use std::collections::HashMap;
#[allow(unused_imports)]
use std::path::{Path, PathBuf};
#[allow(unused_imports)]
use std::sync::Arc;
#[allow(unused_imports)]
use std::time::{Duration, Instant};
#[allow(unused_imports)]
use tokio::sync::Notify;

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

/// ⑳轮（Q-P27）：**运行时改限速**——速率+burst 同改、**桶存量不清零**（禁奖励突发）。
#[tokio::test]
async fn bandwidth_limit_is_adjustable_at_runtime() {
    let engine = DownloadEngine::new(0).expect("engine");
    // 正例：改速后回显一致（engine → bucket 唯一入口）。
    assert_eq!(engine.bandwidth_limit_kbps(), 0, "0=不限速");
    engine.set_bandwidth_limit_kbps(1024);
    assert_eq!(engine.bandwidth_limit_kbps(), 1024);
    engine.set_bandwidth_limit_kbps(0);
    assert_eq!(engine.bandwidth_limit_kbps(), 0, "回到不限速");
    // 反例锚：改速**不清桶存量**（清零 = 奖励突发，违背限速语义）。
    // 观察口径：改速前后存量**相等**（不限速时为 ∞，限速后仍保持 ∞，不改写存量）。
    let bucket = engine.bucket();
    let before = bucket.global_tokens().await;
    engine.set_bandwidth_limit_kbps(2048);
    let after = bucket.global_tokens().await;
    assert_eq!(before, after, "改速不得改写桶存量");
}

/// ⑯轮（Q-P23）：队列快照——列出全部任务 + 进度；
/// **活动任务在前、终态在后**；快照只带 `DownloadProgress`（**禁带 url**：presign 签名）。
#[tokio::test]
async fn snapshot_lists_all_tasks_active_first() {
    let engine = DownloadEngine::new(0).expect("engine");
    let active_id = tid(9001);
    let terminal_id = tid(9002);
    {
        let mut g = engine.tasks.lock().await;
        g.map
            .insert(active_id, terminal_entry(active_id, DownloadState::Running));
        g.map.insert(
            terminal_id,
            terminal_entry(terminal_id, DownloadState::Done),
        );
    }
    let rows = engine.snapshot().await;
    assert_eq!(rows.len(), 2, "快照应列出全部任务");
    assert_eq!(
        rows[0].progress.id, active_id,
        "活动任务应排在终态之前（稳定序）"
    );
    assert_eq!(rows[1].progress.id, terminal_id);
    // 反例锚：快照项类型**不含 url 字段**（类型层面即禁签名泄漏）。
    let _ = rows[0].progress.state;
}

/// ⑱轮（Q-P29 + Q-P28）：快照带**标题**（非敏感）；`retry` 用**内存任务参数**重提交同 id。
#[tokio::test]
async fn snapshot_carries_title_and_retry_reuses_in_memory_task() {
    let engine = Arc::new(DownloadEngine::new(0).expect("engine"));
    let id = tid(9101);
    {
        let mut g = engine.tasks.lock().await;
        let mut entry = terminal_entry(id, DownloadState::Failed("网络中断".to_string()));
        entry.task.url = "http://127.0.0.1/secret?sig=abc".to_string();
        entry.task.title = Some("沙丘 3 · 720p".to_string());
        g.map.insert(id, entry);
    }
    // 正例①：快照带标题（标题非敏感 → 可展示）。
    let rows = engine.snapshot().await;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].title.as_deref(), Some("沙丘 3 · 720p"));
    // 正例②：retry 用内存里的任务参数重提交（同 id → `.part.meta` 在则续传）。
    assert!(engine.retry(id).await, "存在的任务应可重试");
    let table = engine.tasks.lock().await;
    let entry = table.map.get(&id).expect("任务仍在表内");
    assert_eq!(entry.task.url, "http://127.0.0.1/secret?sig=abc");
    assert_eq!(entry.task.title.as_deref(), Some("沙丘 3 · 720p"));
    assert_eq!(
        entry.progress.state,
        DownloadState::Queued,
        "重试应重新入队"
    );
    drop(table);
    // 反例：任务不存在 → false（禁假成功）。
    assert!(!engine.retry(tid(9999)).await, "不存在的任务不得假成功");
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

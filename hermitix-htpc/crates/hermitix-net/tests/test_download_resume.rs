//! test_download_resume：net::download 全域下载引擎的 mockito 进程内契约回归
//! （M1-B；04 §6.3/§1.2 ④；07 §7 口径：mockito = 进程内 127.0.0.1，
//! **不存在「服务端不可达」判定分支**，禁 ignore/skip/early-return）。
//!
//! 用例矩阵：
//! - 完整下载 + 全量 sha256 校验通过（200 单流）
//! - Range 断点续传（预置 `.part`+`.part.meta`，服务端 206 + ETag 一致 → 追加完成）
//! - etag 变更 → 删 `.part` 从头重下
//! - sha256 不符 → 重下 ≤2 次后 Failed（恰好 3 次请求）
//! - 服务端无 Range 支持（200 无 Content-Range）→ 整文件重下
//! - pause/resume：暂停停在 received=0；resume → 完成；终态 pause 返回 false
//! - cancel：删 `.part`/`.meta` + Aborted 终态，取消前零请求
//! - TokenBucket：带宽 0 立即可得；小带宽必须等待；Background 4MB/s 子配额
//! - recover_scan/recover_purge：孤儿 `.part`（无 meta）识别与回收
//! - 纯函数：needs_renew / parse_content_range / safe_url_for_log（签名 query 剥离）

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use hermitix_net::download::{
    needs_renew, parse_content_range, safe_url_for_log, DownloadEngine, DownloadId,
    DownloadPriority, DownloadProgress, DownloadState, DownloadTask, TokenBucket,
    BACKGROUND_CAP_BYTES_PER_SEC, MAX_RETRIES, PRESIGN_RENEW_LEAD_SECS,
};
use sha2::{Digest, Sha256};
use tokio::time::sleep;

const FULL: &[u8] = b"0123456789abcdef"; // 16 字节完整内容
const PREFIX: &[u8] = b"01234567"; // 前 8 字节
const SUFFIX: &[u8] = b"89abcdef"; // 后 8 字节

/// 独立实现的 sha256 十六进制（不复用引擎内部 to_hex，保持校验口径独立）。
fn sha_hex(bytes: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(bytes);
    let mut s = String::new();
    for b in h.finalize() {
        s.push_str(&format!("{b:02x}"));
    }
    s
}

fn engine(kbps: u32) -> Arc<DownloadEngine> {
    Arc::new(DownloadEngine::new(kbps).expect("engine"))
}

fn part_of(dest: &std::path::Path) -> PathBuf {
    PathBuf::from(format!("{}.part", dest.display()))
}

fn meta_of(dest: &std::path::Path) -> PathBuf {
    PathBuf::from(format!("{}.part.meta", dest.display()))
}

async fn wait_terminal(eng: &DownloadEngine, id: DownloadId) -> DownloadProgress {
    for _ in 0..250 {
        if let Some(p) = eng.status(id).await {
            if matches!(p.state, DownloadState::Done | DownloadState::Failed(_)) {
                return p;
            }
        }
        sleep(Duration::from_millis(20)).await;
    }
    panic!("等待任务终态超时");
}

async fn wait_state(eng: &DownloadEngine, id: DownloadId, want: DownloadState) -> DownloadProgress {
    for _ in 0..250 {
        if let Some(p) = eng.status(id).await {
            if p.state == want {
                return p;
            }
            if matches!(p.state, DownloadState::Done | DownloadState::Failed(_)) {
                panic!("任务提前到达终态 {:?}，未等到 {:?}", p.state, want);
            }
        }
        sleep(Duration::from_millis(20)).await;
    }
    panic!("等待状态 {want:?} 超时");
}

// ---------- 1. 完整下载 + sha256 校验 ----------

#[tokio::test]
async fn full_download_verifies_sha256() {
    let mut server = mockito::Server::new_async().await;
    let m = server
        .mock("GET", "/files/a.bin")
        .with_status(200)
        .with_header("content-type", "application/octet-stream")
        .with_body(FULL)
        .expect(1)
        .create_async()
        .await;

    let dir = tempfile::tempdir_in(hermitix_core::tmp::dir()).expect("tempdir");
    let dest = dir.path().join("a.bin");
    let eng = engine(0);
    let id = eng
        .submit(
            DownloadTask::new(
                format!("{}/files/a.bin", server.url()),
                &dest,
                DownloadPriority::Interactive,
            )
            .with_sha256(sha_hex(FULL)),
        )
        .await;

    let p = wait_terminal(&eng, id).await;
    assert!(
        matches!(p.state, DownloadState::Done),
        "state={:?}",
        p.state
    );
    assert_eq!(p.received, FULL.len() as u64);
    assert_eq!(p.total, Some(FULL.len() as u64));
    assert_eq!(p.retry_count, 0);
    assert!(p.sha256_ok);
    assert_eq!(tokio::fs::read(&dest).await.expect("read dest"), FULL);
    assert!(!part_of(&dest).exists(), "完成后 .part 应已重命名");
    m.assert_async().await;
}

// ---------- 2. Range 断点续传 ----------

#[tokio::test]
async fn range_resume_appends_and_verifies() {
    let mut server = mockito::Server::new_async().await;
    let m = server
        .mock("GET", "/files/b.bin")
        .match_header("Range", "bytes=8-")
        .with_status(206)
        .with_header("Content-Range", "bytes 8-15/16")
        .with_header("ETag", "\"v1\"")
        .with_body(SUFFIX)
        .expect(1)
        .create_async()
        .await;

    let dir = tempfile::tempdir_in(hermitix_core::tmp::dir()).expect("tempdir");
    let dest = dir.path().join("b.bin");
    tokio::fs::write(part_of(&dest), PREFIX)
        .await
        .expect("预置 .part（前 8 字节）");
    tokio::fs::write(
        meta_of(&dest),
        r#"{"received_bytes":8,"chunk_bitmap":[],"etag":"\"v1\""}"#,
    )
    .await
    .expect("预置 .part.meta");

    let eng = engine(0);
    let id = eng
        .submit(
            DownloadTask::new(
                format!("{}/files/b.bin", server.url()),
                &dest,
                DownloadPriority::Background,
            )
            .with_sha256(sha_hex(FULL)),
        )
        .await;

    let p = wait_terminal(&eng, id).await;
    assert!(
        matches!(p.state, DownloadState::Done),
        "state={:?}",
        p.state
    );
    assert_eq!(p.received, 16);
    assert!(p.sha256_ok);
    assert_eq!(tokio::fs::read(&dest).await.expect("read dest"), FULL);
    assert!(!part_of(&dest).exists() && !meta_of(&dest).exists());
    m.assert_async().await; // 只发生一次 Range: bytes=8- 续传请求
}

#[tokio::test]
async fn etag_mismatch_restarts_from_zero() {
    let mut server = mockito::Server::new_async().await;
    let stale = server
        .mock("GET", "/files/g.bin")
        .match_header("Range", "bytes=8-")
        .with_status(206)
        .with_header("Content-Range", "bytes 8-15/16")
        .with_header("ETag", "\"v2\"") // 与预置 meta 的 etag=v1 不一致
        .with_body(SUFFIX)
        .expect(1)
        .create_async()
        .await;
    let fresh = server
        .mock("GET", "/files/g.bin")
        .match_header("Range", "bytes=0-")
        .with_status(200)
        .with_body(FULL)
        .expect(1)
        .create_async()
        .await;

    let dir = tempfile::tempdir_in(hermitix_core::tmp::dir()).expect("tempdir");
    let dest = dir.path().join("g.bin");
    tokio::fs::write(part_of(&dest), PREFIX)
        .await
        .expect("预置 .part");
    tokio::fs::write(
        meta_of(&dest),
        r#"{"received_bytes":8,"chunk_bitmap":[],"etag":"\"v1\""}"#,
    )
    .await
    .expect("预置 .part.meta（etag=v1）");

    let eng = engine(0);
    let id = eng
        .submit(
            DownloadTask::new(
                format!("{}/files/g.bin", server.url()),
                &dest,
                DownloadPriority::Background,
            )
            .with_sha256(sha_hex(FULL)),
        )
        .await;

    let p = wait_terminal(&eng, id).await;
    assert!(
        matches!(p.state, DownloadState::Done),
        "state={:?}",
        p.state
    );
    assert_eq!(tokio::fs::read(&dest).await.expect("read dest"), FULL);
    stale.assert_async().await;
    fresh.assert_async().await;
}

// ---------- 3. sha256 不符：重下 ≤2 次后 Failed ----------

#[tokio::test]
async fn sha256_mismatch_redownloads_then_fails() {
    let mut server = mockito::Server::new_async().await;
    let m = server
        .mock("GET", "/files/c.bin")
        .with_status(200)
        .with_body(vec![b'x'; 16]) // 坏 body：期望值是 FULL 的 sha
        .expect(MAX_RETRIES as usize + 1) // 1 次原始 + 2 次重下
        .create_async()
        .await;

    let dir = tempfile::tempdir_in(hermitix_core::tmp::dir()).expect("tempdir");
    let dest = dir.path().join("c.bin");
    let eng = engine(0);
    let id = eng
        .submit(
            DownloadTask::new(
                format!("{}/files/c.bin", server.url()),
                &dest,
                DownloadPriority::Background,
            )
            .with_sha256(sha_hex(FULL)),
        )
        .await;

    let p = wait_terminal(&eng, id).await;
    match &p.state {
        DownloadState::Failed(msg) => assert!(msg.contains("sha256"), "msg={msg}"),
        other => panic!("应失败，实际 {other:?}"),
    }
    assert!(!p.sha256_ok);
    assert_eq!(p.retry_count, MAX_RETRIES + 1);
    assert!(!dest.exists(), "校验不符不得留下目标文件");
    assert!(!part_of(&dest).exists(), "重下失败应清理 .part");
    m.assert_async().await; // 恰好 3 次，无更多重试
}

// ---------- 4. 服务端无 Range 支持：整文件重下 ----------

#[tokio::test]
async fn no_range_support_redownloads_whole_file() {
    let mut server = mockito::Server::new_async().await;
    let m = server
        .mock("GET", "/files/d.bin")
        .with_status(200) // 无 Content-Range：服务端忽略 Range
        .with_body(FULL)
        .expect(2) // 首次带 Range: bytes=8- 被忽略 + 从头整文件
        .create_async()
        .await;

    let dir = tempfile::tempdir_in(hermitix_core::tmp::dir()).expect("tempdir");
    let dest = dir.path().join("d.bin");
    tokio::fs::write(part_of(&dest), PREFIX)
        .await
        .expect("预置 .part");
    tokio::fs::write(
        meta_of(&dest),
        r#"{"received_bytes":8,"chunk_bitmap":[],"etag":null}"#,
    )
    .await
    .expect("预置 .part.meta");

    let eng = engine(0);
    let id = eng
        .submit(
            DownloadTask::new(
                format!("{}/files/d.bin", server.url()),
                &dest,
                DownloadPriority::Background,
            )
            .with_sha256(sha_hex(FULL)),
        )
        .await;

    let p = wait_terminal(&eng, id).await;
    assert!(
        matches!(p.state, DownloadState::Done),
        "state={:?}",
        p.state
    );
    assert_eq!(tokio::fs::read(&dest).await.expect("read dest"), FULL);
    m.assert_async().await;
}

// ---------- 5. pause / resume ----------

#[tokio::test]
async fn pause_holds_progress_and_resume_completes() {
    let mut server = mockito::Server::new_async().await;
    let m = server
        .mock("GET", "/files/e.bin")
        .with_status(200)
        .with_body(FULL)
        .expect(1)
        .create_async()
        .await;

    let dir = tempfile::tempdir_in(hermitix_core::tmp::dir()).expect("tempdir");
    let dest = dir.path().join("e.bin");
    let eng = engine(0);
    // mockito 1.7 无响应延迟手段，用「提交即暂停」确定性复现暂停语义（04 §6.3）。
    let id = eng
        .submit(
            DownloadTask::new(
                format!("{}/files/e.bin", server.url()),
                &dest,
                DownloadPriority::Background,
            )
            .with_sha256(sha_hex(FULL))
            .with_paused(true),
        )
        .await;

    let p = wait_state(&eng, id, DownloadState::Paused).await;
    assert_eq!(p.received, 0, "暂停期间不得有进度");
    assert!(!part_of(&dest).exists(), "未发起请求，不应产生 .part");

    assert!(eng.resume(id).await, "resume 应成功");
    let p = wait_terminal(&eng, id).await;
    assert!(
        matches!(p.state, DownloadState::Done),
        "state={:?}",
        p.state
    );
    assert_eq!(tokio::fs::read(&dest).await.expect("read dest"), FULL);
    assert!(!eng.pause(id).await, "终态任务 pause 应返回 false");
    m.assert_async().await;
}

#[tokio::test]
async fn cancel_removes_part_files_and_marks_aborted() {
    let mut server = mockito::Server::new_async().await;
    let m = server
        .mock("GET", "/files/f.bin")
        .with_status(200)
        .with_body(FULL)
        .expect(0) // 取消（暂停态）前不得发出任何请求
        .create_async()
        .await;

    let dir = tempfile::tempdir_in(hermitix_core::tmp::dir()).expect("tempdir");
    let dest = dir.path().join("f.bin");
    tokio::fs::write(part_of(&dest), PREFIX)
        .await
        .expect("预置 .part");
    tokio::fs::write(
        meta_of(&dest),
        r#"{"received_bytes":8,"chunk_bitmap":[],"etag":null}"#,
    )
    .await
    .expect("预置 .part.meta");

    let eng = engine(0);
    let id = eng
        .submit(
            DownloadTask::new(
                format!("{}/files/f.bin", server.url()),
                &dest,
                DownloadPriority::Background,
            )
            .with_paused(true),
        )
        .await;
    wait_state(&eng, id, DownloadState::Paused).await;

    assert!(eng.cancel(id).await, "取消应成功");
    assert!(
        !part_of(&dest).exists() && !meta_of(&dest).exists(),
        "取消应删 .part/.meta"
    );
    assert!(!dest.exists(), "取消不得产生目标文件");
    match eng.status(id).await.map(|p| p.state) {
        Some(DownloadState::Failed(msg)) => assert!(msg.contains("已取消"), "msg={msg}"),
        other => panic!("应 Aborted 终态，实际 {other:?}"),
    }
    m.assert_async().await;
}

// ---------- 6. TokenBucket 限速 ----------

#[tokio::test]
async fn token_bucket_zero_bandwidth_is_unlimited() {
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
async fn token_bucket_small_bandwidth_waits() {
    let b = TokenBucket::new(8); // 8 kbps = 1000 B/s，burst=1000B
    b.acquire(DownloadPriority::Playback, 1024).await; // burst 内立即可得
    let started = Instant::now();
    b.acquire(DownloadPriority::Playback, 1024).await; // 桶空：按速率补充，约 1s
    assert!(
        started.elapsed() >= Duration::from_millis(900),
        "小带宽必须等待"
    );
}

#[tokio::test]
async fn token_bucket_background_cap_4mbps() {
    let b = TokenBucket::new(0); // 账户不限，Background 仍受限
    b.acquire(DownloadPriority::Background, 4 * 1024 * 1024)
        .await; // burst=4MB 内
    let started = Instant::now();
    b.acquire(DownloadPriority::Background, 2 * 1024 * 1024)
        .await; // 4MB/s：约 0.5s
    assert!(
        started.elapsed() >= Duration::from_millis(300),
        "Background 默认 {BACKGROUND_CAP_BYTES_PER_SEC}B/s 子配额必须限速"
    );
}

// ---------- 7. 崩溃恢复 ----------

#[tokio::test]
async fn recover_scan_flags_orphan_parts_only() {
    let dir = tempfile::tempdir_in(hermitix_core::tmp::dir()).expect("tempdir");
    let orphan = dir.path().join("a.mkv.part");
    tokio::fs::write(&orphan, b"partial-payload")
        .await
        .expect("孤儿 .part");
    let live = dir.path().join("b.mkv.part");
    tokio::fs::write(&live, b"ab")
        .await
        .expect("有 meta 的 .part");
    tokio::fs::write(
        dir.path().join("b.mkv.part.meta"),
        r#"{"received_bytes":2,"chunk_bitmap":[],"etag":null}"#,
    )
    .await
    .expect("live meta");
    tokio::fs::write(dir.path().join("done.mkv"), b"ok")
        .await
        .expect("完成文件");

    let eng = engine(0);
    let orphans = eng.recover_scan(dir.path()).await;
    assert_eq!(orphans.len(), 1, "只有无 meta 的 .part 是孤儿");
    assert_eq!(orphans[0].part_path, orphan);
    assert_eq!(orphans[0].size_bytes, "partial-payload".len() as u64);

    assert_eq!(eng.recover_purge(dir.path()).await, 1);
    assert!(!orphan.exists(), "孤儿 .part 应被回收");
    assert!(live.exists(), "有 meta 的 .part 可续传，不得回收");
}

// ---------- 8. 纯函数 ----------

#[tokio::test]
async fn pure_helpers_behave() {
    let now = 1_000;
    assert!(!needs_renew(now + PRESIGN_RENEW_LEAD_SECS + 1, now));
    assert!(
        needs_renew(now + PRESIGN_RENEW_LEAD_SECS, now),
        "到期前 5 分钟即需重取"
    );
    assert!(needs_renew(now - 100, now), "已过期必须重取");
    assert_eq!(
        parse_content_range("bytes 8-15/16"),
        Some((8, 15, Some(16)))
    );
    assert_eq!(parse_content_range("bytes 0-3/*"), Some((0, 3, None)));
    assert_eq!(parse_content_range("junk"), None);
    let safe = safe_url_for_log("https://host:8443/api/x/download?token=SECRET&exp=99");
    assert_eq!(safe, "https://host:8443/api/x/download");
    assert!(!safe.contains("SECRET"), "presign 签名禁入日志");
}

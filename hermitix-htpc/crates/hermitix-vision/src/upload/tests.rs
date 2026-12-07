#![cfg(test)]
#[allow(unused_imports)]
use super::engine::*;
#[allow(unused_imports)]
use super::types::*;
#[allow(unused_imports)]
use super::*;
#[allow(unused_imports)]
use crate::client::{VisionClient, VisionError};
#[allow(unused_imports)]
use crate::db::uploads;
#[allow(unused_imports)]
use crate::heic;
#[allow(unused_imports)]
use hermitix_net::Queue;
#[allow(unused_imports)]
use serde::Deserialize;
#[allow(unused_imports)]
use sqlx::SqlitePool;
#[allow(unused_imports)]
use std::collections::HashMap;
#[allow(unused_imports)]
use std::path::{Path, PathBuf};
#[allow(unused_imports)]
use std::sync::Mutex;
#[allow(unused_imports)]
use std::time::Duration;
#[allow(unused_imports)]
use tokio::sync::watch;

#[allow(unused_imports)]
use super::*;
#[allow(unused_imports)]
use crate::db::run_migrations;

async fn pool() -> SqlitePool {
    let pool = crate::db::connect("sqlite::memory:").await.unwrap();
    run_migrations(&pool).await.unwrap();
    pool
}

async fn tmp_dir(tag: &str) -> PathBuf {
    let dir = hermitix_core::tmp::dir().join(format!(
        "hermitix-vision-upload-{tag}-{}",
        uuid::Uuid::new_v4()
    ));
    tokio::fs::create_dir_all(&dir).await.unwrap();
    dir
}

/// 任务构造：id=uuid v4 每次不同、filename 派生、初始 queued/attempts=0。
#[test]
fn task_new_generates_uuid_and_derives_filename() {
    let a = UploadTask::new("D:/photos/holiday.HEIC", Some("g1".into()));
    let b = UploadTask::new("D:/photos/holiday.HEIC", Some("g1".into()));
    assert_ne!(a.id, b.id, "id 客户端 UUID 每次生成不同（不同步）");
    assert!(uuid::Uuid::parse_str(&a.id).is_ok(), "id 为合法 UUID");
    assert_eq!(a.filename, "holiday.HEIC");
    assert_eq!(a.file_path, Path::new("D:/photos/holiday.HEIC"));
    assert_eq!(a.gallery_id.as_deref(), Some("g1"));
    assert_eq!(a.status, UploadStatus::Queued);
    assert_eq!(a.attempts, 0);
    assert!(a.last_error.is_none());
    // 无文件名路径（跨平台根路径）：filename 空串 → 预检 MissingFilename 拒。
    let odd = UploadTask::new("/", None);
    assert!(odd.filename.is_empty());
    assert!(odd.gallery_id.is_none());
}

/// 扩展名解析与白名单：9 种全收、大小写不敏感、目录分隔符不影响、末段扩展名。
#[test]
fn ext_of_and_whitelist_cover_nine_types_case_insensitive() {
    for ext in UPLOAD_EXT_WHITELIST {
        assert!(is_ext_allowed(&format!("a.{ext}")), "{ext} 应在白名单");
    }
    assert_eq!(UPLOAD_EXT_WHITELIST.len(), 9, "白名单恰 9 种");
    assert!(is_ext_allowed("a.JPG"), "大小写不敏感（服务端同款归一）");
    assert!(is_ext_allowed("dir/pic.PNG"), "目录分隔符不影响扩展名解析");
    assert_eq!(ext_of("a").as_deref(), None, "无扩展名");
    assert_eq!(
        ext_of("archive.tar.gz").as_deref(),
        Some("gz"),
        "取末段扩展名"
    );
    assert!(!is_ext_allowed("notes.txt"));
    assert!(!is_ext_allowed("shell.html"));
    assert!(!is_ext_allowed("no_ext_file"));
    // jpeg→jpg 服务端归一，但客户端白名单两位都收（jpeg 是服务端第 2 项）。
    assert!(is_ext_allowed("a.jpeg"));
}

/// 本地预检矩阵：文件名/扩展名/空文件/超限全拒；恰达上限与未知体积放行；
/// 拒绝文案禁带 file_path（§9 纪律：只含扩展名/字节数）。
#[test]
fn local_precheck_matrix() {
    assert_eq!(local_precheck("", None), Some(LocalReject::MissingFilename));
    assert_eq!(
        local_precheck("   ", None),
        Some(LocalReject::MissingFilename)
    );
    assert_eq!(
        local_precheck("a", None),
        Some(LocalReject::MissingExtension)
    );
    assert_eq!(
        local_precheck("a.txt", None),
        Some(LocalReject::BadExtension("txt".into()))
    );
    assert_eq!(
        local_precheck("a.jpg", Some(0)),
        Some(LocalReject::EmptyFile)
    );
    assert_eq!(
        local_precheck("a.jpg", Some(MAX_UPLOAD_BYTES + 1)),
        Some(LocalReject::TooLarge(MAX_UPLOAD_BYTES + 1))
    );
    assert_eq!(
        local_precheck("a.jpg", Some(MAX_UPLOAD_BYTES)),
        None,
        "恰达上限放行"
    );
    assert_eq!(local_precheck("a.jpg", Some(1024)), None);
    assert_eq!(
        local_precheck("a.jpg", None),
        None,
        "取不到体积时体积项放行（读后兜底）"
    );
    let msg = LocalReject::BadExtension("exe".into()).to_string();
    assert!(
        msg.contains("exe") && !msg.contains("a.exe"),
        "文案不带路径: {msg}"
    );
}

/// 五态 ↔ db 文本往返 + 终态判定（恢复清扫依据）。
#[test]
fn status_db_roundtrip_and_terminal() {
    for s in [
        UploadStatus::Queued,
        UploadStatus::Uploading,
        UploadStatus::Done,
        UploadStatus::Failed,
        UploadStatus::Canceled,
    ] {
        assert_eq!(status_from_db(s.as_db_str()), Some(s));
    }
    assert_eq!(status_from_db("pending"), None, "闭集外拒");
    assert!(UploadStatus::Done.is_terminal() && UploadStatus::Canceled.is_terminal());
    assert!(
        !UploadStatus::Queued.is_terminal()
            && !UploadStatus::Uploading.is_terminal()
            && !UploadStatus::Failed.is_terminal()
    );
}

/// Photo DTO 双轨 serde：camelCase 主命名 + snake_case alias 同收，缺省字段可省。
#[tokio::test]
async fn photo_dto_dual_naming_serde() {
    let camel = r#"{"id":"p1","objectKey":"photos/upload/x.jpg","galleryId":"g1",
        "fileSize":2048,"width":1920,"height":1080,"format":"jpg",
        "takenAt":"2026-11-29T10:00:00","thumbKey":"photos/upload/x.thumb.jpg"}"#;
    let snake = r#"{"id":"p1","object_key":"photos/upload/x.jpg","gallery_id":"g1",
        "file_size":2048,"width":1920,"height":1080,"format":"jpg",
        "taken_at":"2026-11-29T10:00:00","thumb_key":"photos/upload/x.thumb.jpg"}"#;
    let a: PhotoDto = serde_json::from_str(camel).unwrap();
    let b: PhotoDto = serde_json::from_str(snake).unwrap();
    assert_eq!(a, b, "camelCase 主命名 + snake_case alias 双收");
    assert_eq!(a.id, "p1");
    assert_eq!(a.file_size, Some(2048));
    assert_eq!(a.format.as_deref(), Some("jpg"));
    let minimal: PhotoDto = serde_json::from_str(r#"{"id":"p2"}"#).unwrap();
    assert!(minimal.object_key.is_none() && minimal.thumb_key.is_none());
}

/// 退避：429 优先 Retry-After 秒数（截断上限）；无秒数才指数起步。
#[test]
fn retry_delay_rate_limited_prefers_retry_after() {
    let e = VisionError::RateLimited {
        retry_after_secs: Some(30),
    };
    assert_eq!(
        retry_delay(1, &e),
        Some(Duration::from_secs(30)),
        "429 优先 Retry-After 秒数（04 §2.3）"
    );
    let big = VisionError::RateLimited {
        retry_after_secs: Some(9_999),
    };
    assert_eq!(
        retry_delay(1, &big),
        Some(Duration::from_secs(MAX_RETRY_AFTER_SECS)),
        "服务端异常大值截断（防挂死队列）"
    );
    let no_hint = VisionError::RateLimited {
        retry_after_secs: None,
    };
    assert_eq!(
        retry_delay(1, &no_hint),
        Some(Duration::from_millis(RETRY_BASE_MS))
    );
    assert_eq!(
        retry_delay(2, &no_hint),
        Some(Duration::from_millis(RETRY_BASE_MS * 2))
    );
}

/// 退避：指数翻倍+封顶、尝试耗尽给 None、可/不可重试分类。
#[test]
fn retry_delay_exponential_cap_and_giveup() {
    let e = VisionError::Internal(String::from("连接超时"));
    assert_eq!(retry_delay(1, &e), Some(Duration::from_millis(1_000)));
    assert_eq!(retry_delay(3, &e), Some(Duration::from_millis(4_000)));
    assert_eq!(
        retry_delay(4, &e),
        Some(Duration::from_millis(RETRY_MAX_MS)),
        "第 4 次重试即封顶 8s"
    );
    assert_eq!(
        retry_delay(MAX_UPLOAD_ATTEMPTS, &e),
        None,
        "尝试耗尽：None=不再重试（转 failed 终态）"
    );
    assert_eq!(retry_delay(MAX_UPLOAD_ATTEMPTS + 1, &e), None);
    let ext = VisionError::External {
        service: "storage".into(),
        message: "degraded".into(),
    };
    assert!(retry_delay(1, &ext).is_some(), "502 外部依赖可重试");
    for non_retryable in [
        VisionError::Validation(String::from("不支持")),
        VisionError::NotFound(String::from("x")),
        VisionError::Forbidden,
        VisionError::Unauthorized,
    ] {
        assert_eq!(
            retry_delay(1, &non_retryable),
            None,
            "{non_retryable:?} 不重试"
        );
    }
}

/// 抖动边界 0.75..1.25 倍 + NaN 不 panic；pseudo_roll 按 attempt 确定性落在 [0,1)。
#[test]
fn jitter_bounds_and_pseudo_roll_deterministic() {
    let base = Duration::from_millis(1_000);
    assert_eq!(
        jittered(base, 0.0),
        Duration::from_millis(750),
        "下界 0.75×"
    );
    assert_eq!(
        jittered(base, 0.5),
        Duration::from_millis(1_000),
        "中位不变"
    );
    assert_eq!(
        jittered(base, 1.0),
        Duration::from_millis(1_250),
        "上界 1.25×"
    );
    assert!(jittered(base, f64::NAN) <= base, "NaN 回落下界不 panic");
    assert!(jittered(base, -3.0) <= base, "越界回落不 panic");
    for attempt in 1..8u32 {
        let r = pseudo_roll(attempt);
        assert!((0.0..1.0).contains(&r), "roll 应在 [0,1)：{r}");
        assert_eq!(pseudo_roll(attempt), r, "同 attempt 稳定（可钉死）");
    }
}

// 注：读文件进度测试已随流式化删除（P1-2，run_upload 不再整读文件，
// 进度=发送态）；覆盖见 `run_upload_streams_file_body_and_reports_progress`
// 与 net 层 `file_raw_body_streams_chunks_and_reports_progress`（双口径）。

/// 入队持久化：queued 行 + photo_ref=None + 会话登记（路径/图库恢复解析源）。
#[tokio::test]
async fn enqueue_persists_queued_row_and_session() {
    let pool = pool().await;
    let session = UploadSession::new();
    let task = UploadTask::new("D:/photos/a.jpg", Some("g1".into()));
    enqueue_upload_task(&pool, &task, &session).await.unwrap();
    let row = uploads::get_upload(&pool, &task.id)
        .await
        .unwrap()
        .expect("行应在");
    assert_eq!(row.status, "queued");
    assert_eq!(row.photo_ref, None, "enqueue 时服务端 photo 未产生");
    assert_eq!(row.attempts, 0);
    // 会话登记：恢复期路径解析源（db 行不含 file_path，缺口②）。
    assert_eq!(
        session.path_of(&task.id),
        Some(PathBuf::from("D:/photos/a.jpg"))
    );
    assert_eq!(session.gallery_of(&task.id).as_deref(), Some("g1"));
    // 预检会失败的任务同样可入队（失败登记见 run_upload）。
    let bad = UploadTask::new("D:/photos/a.txt", None);
    enqueue_upload_task(&pool, &bad, &session).await.unwrap();
    assert_eq!(
        uploads::list_by_status(&pool, "queued", 10)
            .await
            .unwrap()
            .len(),
        2
    );
    session.forget(&task.id);
    assert!(session.path_of(&task.id).is_none());
}

/// run_upload 本地预检拒（坏扩展名）：failed 终态 + attempts=1 + last_error，
/// 不触网（无进度帧）；客户端构造零网络（connect 仅 URL 归一）。
#[tokio::test]
async fn run_upload_rejects_bad_extension_locally() {
    let pool = pool().await;
    let session = UploadSession::new();
    let client = VisionClient::connect("192.168.1.10")
        .await
        .expect("connect");
    let dir = tmp_dir("badext").await;
    let file = dir.join("a.txt");
    tokio::fs::write(&file, b"not an image").await.unwrap();
    let task = UploadTask::new(file.clone(), None);
    enqueue_upload_task(&pool, &task, &session).await.unwrap();
    let (_tx, rx) = watch::channel(RunnerControl::Run);
    let progresses = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let sink = std::sync::Arc::clone(&progresses);
    let outcome = run_upload(&client, &pool, &task, &rx, move |p| {
        sink.lock().unwrap().push(p)
    })
    .await;
    assert_eq!(
        outcome,
        UploadOutcome::Failed(String::from("不支持的图片扩展名: txt"))
    );
    let row = uploads::get_upload(&pool, &task.id)
        .await
        .unwrap()
        .expect("行应在");
    assert_eq!(row.status, "failed", "本地预检拒→failed 终态");
    assert_eq!(row.attempts, 1, "mark_attempt 登记一次");
    assert_eq!(row.last_error.as_deref(), Some("不支持的图片扩展名: txt"));
    assert!(
        progresses.lock().unwrap().is_empty(),
        "预检在读文件前拒，无进度帧"
    );
    let _ = tokio::fs::remove_dir_all(&dir).await;
}

/// run_upload 控制通道：暂停=保留 queued 不动 attempts；取消=canceled 终态+登记。
#[tokio::test]
async fn run_upload_pause_keeps_queued_and_cancel_marks_canceled() {
    let pool = pool().await;
    let session = UploadSession::new();
    let client = VisionClient::connect("192.168.1.10")
        .await
        .expect("connect");
    let task = UploadTask::new("D:/photos/a.jpg", None);
    enqueue_upload_task(&pool, &task, &session).await.unwrap();

    // 暂停：取消在途+保留 queued（尚未触网，attempts 不动——续传入口保留）。
    let (_tx_pause, rx_pause) = watch::channel(RunnerControl::Pause);
    assert_eq!(
        run_upload(&client, &pool, &task, &rx_pause, |_| {}).await,
        UploadOutcome::Paused
    );
    let row = uploads::get_upload(&pool, &task.id).await.unwrap().unwrap();
    assert_eq!(row.status, "queued", "暂停保留 queued 可续传");
    assert_eq!(row.attempts, 0);

    // 取消：canceled 终态 + attempts+1 + last_error=已取消（恢复期随终态清扫）。
    let (_tx_cancel, rx_cancel) = watch::channel(RunnerControl::Cancel);
    assert_eq!(
        run_upload(&client, &pool, &task, &rx_cancel, |_| {}).await,
        UploadOutcome::Canceled
    );
    let row2 = uploads::get_upload(&pool, &task.id).await.unwrap().unwrap();
    assert_eq!(row2.status, "canceled");
    assert_eq!(row2.attempts, 1);
    assert_eq!(row2.last_error.as_deref(), Some("已取消"));
}

/// 崩溃恢复：终态清扫出队+forget；queued/failed 续传（attempts 延续=整文件重传）；
/// 无会话路径行计 unresolved（跨进程会话丢失，需调用方补 remember）。
#[tokio::test]
async fn recover_queue_cleans_terminal_and_resumes_pending() {
    let pool = pool().await;
    let session = UploadSession::new();
    uploads::enqueue_upload(&pool, "u-queued", None, "D:/p/a.jpg")
        .await
        .unwrap();
    uploads::enqueue_upload(&pool, "u-failed", None, "D:/p/b.png")
        .await
        .unwrap();
    uploads::enqueue_upload(&pool, "u-done", None, "D:/p/c.jpg")
        .await
        .unwrap();
    uploads::enqueue_upload(&pool, "u-canceled", None, "D:/p/d.jpg")
        .await
        .unwrap();
    uploads::transition_upload(&pool, "u-failed", "failed")
        .await
        .unwrap();
    uploads::mark_attempt(&pool, "u-failed", "连接超时")
        .await
        .unwrap();
    uploads::transition_upload(&pool, "u-done", "done")
        .await
        .unwrap();
    uploads::transition_upload(&pool, "u-canceled", "canceled")
        .await
        .unwrap();
    session.remember("u-queued", Path::new("D:/p/a.jpg"), Some("g1".into()));
    session.remember("u-failed", Path::new("D:/p/b.png"), None);
    session.remember("u-canceled", Path::new("D:/p/d.jpg"), None);

    let report = recover_queue(&pool, &session, RECOVER_SCAN_LIMIT)
        .await
        .unwrap();
    assert_eq!(report.removed_terminal, 2, "done/canceled 出队");
    assert!(uploads::get_upload(&pool, "u-done")
        .await
        .unwrap()
        .is_none());
    assert!(uploads::get_upload(&pool, "u-canceled")
        .await
        .unwrap()
        .is_none());
    assert!(session.path_of("u-canceled").is_none(), "终态随行 forget");
    assert_eq!(report.resumed.len(), 2, "queued/failed 可续传");
    assert_eq!(report.unresolved, 0);
    let resumed_failed = report
        .resumed
        .iter()
        .find(|t| t.id == "u-failed")
        .expect("failed 行应续传");
    assert_eq!(resumed_failed.status, UploadStatus::Failed);
    assert_eq!(
        resumed_failed.attempts, 1,
        "attempts 延续（续传=整文件重传计数）"
    );
    assert_eq!(resumed_failed.last_error.as_deref(), Some("连接超时"));
    assert_eq!(resumed_failed.filename, "b.png");
    let resumed_queued = report
        .resumed
        .iter()
        .find(|t| t.id == "u-queued")
        .expect("queued 行应续传");
    assert_eq!(
        resumed_queued.gallery_id.as_deref(),
        Some("g1"),
        "galleryId 会话补偿（db 无此列，缺口②）"
    );

    // 无会话路径的 queued 行：计 unresolved（调用方补 remember 后再恢复）。
    uploads::enqueue_upload(&pool, "u-orphan", None, "D:/p/e.jpg")
        .await
        .unwrap();
    let report2 = recover_queue(&pool, &session, RECOVER_SCAN_LIMIT)
        .await
        .unwrap();
    assert_eq!(report2.resumed.len(), 2, "有路径行继续可续传");
    assert_eq!(report2.unresolved, 1, "orphan 行无会话路径");
}

/// HEIC 接线：非 HEIC 不登记；heic 原图转码不可用（非 ftyp 字节容器自检失败 →
/// try_make_jpeg_preview=None）→ 降级跳过；原图不可读同样降级（不连坐上传成功态）。
#[tokio::test]
async fn heic_wiring_not_heic_and_degraded_skip() {
    let client = VisionClient::connect("192.168.1.10")
        .await
        .expect("connect");
    assert!(is_heic_format(Some("heic")));
    assert!(is_heic_format(Some("HEIF")));
    assert!(!is_heic_format(Some("jpg")));
    assert!(!is_heic_format(None));

    let dir = tmp_dir("heic").await;
    let p_jpg: PhotoDto = serde_json::from_str(r#"{"id":"p1","format":"jpg"}"#).unwrap();
    let jpg_file = dir.join("a.jpg");
    tokio::fs::write(&jpg_file, b"\xFF\xD8\xFF\xE0rest")
        .await
        .unwrap();
    assert_eq!(
        register_heic_thumb_source(&client, &p_jpg, &jpg_file)
            .await
            .unwrap(),
        ThumbSourceOutcome::NotHeic,
        "非 HEIC 原图不登记（零网络）"
    );

    let p_heic: PhotoDto = serde_json::from_str(r#"{"id":"p2","format":"heic"}"#).unwrap();
    let fake = dir.join("fake.heic");
    tokio::fs::write(&fake, vec![0u8; 64]).await.unwrap();
    assert_eq!(
        register_heic_thumb_source(&client, &p_heic, &fake)
            .await
            .unwrap(),
        ThumbSourceOutcome::SkippedDegraded,
        "容器自检失败 → None → 降级跳过（禁虚假承诺）"
    );

    let missing = dir.join("gone.heic");
    assert_eq!(
        register_heic_thumb_source(&client, &p_heic, &missing)
            .await
            .unwrap(),
        ThumbSourceOutcome::SkippedDegraded,
        "原图不可读：降级跳过（不连坐）"
    );
    let _ = tokio::fs::remove_dir_all(&dir).await;
}

/// 续传预算总量语义（D19 回归）：db attempts 延续进 run_upload 本地 attempt——
/// 恢复的 task 历史尝试已累计到 MAX（预算耗尽）时，首次可重试失败（500）即转
/// failed 终态，不再获得全新 5 次重试预算：mockito mock 恰 1 次（零重试往返），
/// db attempts 只再记 1 次。全新 task（attempts=0）行为不变由其余用例覆盖。
#[tokio::test]
async fn run_upload_carries_attempt_budget_from_task() {
    let pool = pool().await;
    let session = UploadSession::new();
    let mut server = mockito::Server::new_async().await;
    let m = server
        .mock("POST", "/api/vision/upload")
        .match_query(mockito::Matcher::Any)
        .with_status(500)
        .expect(1)
        .create_async()
        .await;
    let client = VisionClient::connect(server.url().as_str())
        .await
        .expect("client");
    // Host 信封 Bearer（user 信息非上传链路必需，传 None）。
    client
        .tokens()
        .apply(String::from("at-test"), None, 3600, None)
        .await;
    let dir = tmp_dir("budget").await;
    let file = dir.join("a.jpg");
    tokio::fs::write(&file, b"\xFF\xD8\xFF\xE0rest")
        .await
        .unwrap();
    let mut task = UploadTask::new(file.clone(), None);
    enqueue_upload_task(&pool, &task, &session).await.unwrap();
    // 模拟恢复态：历史 5 次尝试已耗尽（跨进程重启后恢复的 failed 行）。
    for _ in 0..MAX_UPLOAD_ATTEMPTS {
        uploads::mark_attempt(&pool, &task.id, "历史失败")
            .await
            .unwrap();
    }
    task.attempts = MAX_UPLOAD_ATTEMPTS;
    let (_tx, rx) = watch::channel(RunnerControl::Run);
    let outcome = run_upload(&client, &pool, &task, &rx, |_| {}).await;
    assert!(
        matches!(outcome, UploadOutcome::Failed(_)),
        "预算耗尽：首次 500 即 failed 终态"
    );
    let row = uploads::get_upload(&pool, &task.id)
        .await
        .unwrap()
        .expect("行应在");
    assert_eq!(row.status, "failed");
    assert_eq!(
        row.attempts,
        MAX_UPLOAD_ATTEMPTS as i64 + 1,
        "仅再记 1 次（无重试往返：attempt 从 task.attempts 起步即 ≥MAX）"
    );
    m.assert_async().await;
    let _ = tokio::fs::remove_dir_all(&dir).await;
}

/// P1-2 流式上传端到端：文件经 net `RawBody::File` 分块流转发（禁整读进堆），
/// mockito 收完整字节 + content-type 头；进度帧=已送字节/总字节（末帧=读完、
/// 单调不减、200KB/64KB=4 帧、attempt=1）；done → db 行出队清、回 Photo 实体。
#[tokio::test]
async fn run_upload_streams_file_body_and_reports_progress() {
    let pool = pool().await;
    let session = UploadSession::new();
    let payload = vec![7u8; 200_000];
    let mut server = mockito::Server::new_async().await;
    let m = server
        .mock("POST", "/api/vision/upload")
        .match_query(mockito::Matcher::Any)
        .match_header("content-type", "application/octet-stream")
        .match_body(payload.clone())
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(
            r#"{"code":"ok","message":"","traceId":"t_u","data":{"id":"p_stream","format":"jpg"}}"#,
        )
        .create_async()
        .await;
    let client = VisionClient::connect(server.url().as_str())
        .await
        .expect("client");
    // Host 信封 Bearer（user 信息非上传链路必需，传 None）。
    client
        .tokens()
        .apply(String::from("at-test"), None, 3600, None)
        .await;
    let dir = tmp_dir("stream").await;
    let file = dir.join("big.jpg");
    tokio::fs::write(&file, &payload).await.unwrap();
    let task = UploadTask::new(file.clone(), None);
    enqueue_upload_task(&pool, &task, &session).await.unwrap();
    let (_tx, rx) = watch::channel(RunnerControl::Run);
    let progress = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let sink = std::sync::Arc::clone(&progress);
    let outcome = run_upload(&client, &pool, &task, &rx, move |p| {
        sink.lock().unwrap().push(p);
    })
    .await;
    match outcome {
        UploadOutcome::Done(photo) => assert_eq!(photo.id, "p_stream"),
        other => panic!("应 Done，实为 {other:?}"),
    }
    m.assert_async().await;
    assert!(
        uploads::get_upload(&pool, &task.id)
            .await
            .unwrap()
            .is_none(),
        "done 即出队"
    );
    {
        let frames = progress.lock().unwrap();
        assert_eq!(frames.len(), 4, "200KB/64KB=4 帧（末帧 4096 不齐）");
        let last = frames.last().expect("应有帧");
        assert_eq!(last.bytes_done, 200_000, "末帧=读完");
        assert_eq!(last.bytes_total, 200_000, "总字节取自 metadata");
        assert!(frames.iter().all(|p| p.attempt == 1), "attempt 从 1 起");
        assert!(
            frames
                .windows(2)
                .all(|w| w[0].bytes_done <= w[1].bytes_done),
            "进度帧单调不减: {frames:?}"
        );
    }
    let _ = tokio::fs::remove_dir_all(&dir).await;
}

//! 媒体下载队列桥（rule-22 按主题拆分；app/src/media.rs 母册留指针）。
//!
//! 内容：下载队列加载（快照 → UI 自持结构）+ 暂停/恢复/取消/续传四个动作
//! + **发起下载**（⑲轮）+ **设置限速**（⑳轮 Q-P27）。
//!
//! 关键口径：
//! - 数据源 = **全域唯一** engine（app/src/download.rs，⑯轮进程级单例）；
//! - 快照**不含 url**（presign 签名禁入 UI）；**含标题**（⑱轮 Q-P29，标题非敏感）；
//! - **续传**：上层只传 id → engine 用**内存中的任务参数**重提交同 id（⑱轮 Q-P28，
//!   url 不出 engine，禁持久化天然满足）；
//! - **限速**：运行时生效（改 engine 令牌桶）+ `[network] bandwidth_limit_kbps` 持久化
//!   （⑳轮 Q-P27；**唯一持久化位置**；写盘失败 → 回滚运行时值，不留分裂态）；
//! - UI 自持结构（禁 UI 引用 net 类型）。

use super::*;

/// 加载下载队列（⑰轮 · `media.downloads` 页）。
///
/// 队列为空 → 仍回**空列表**（不是错误：当前没有下载任务是正常态）。
pub(super) async fn load_downloads() -> Vec<MediaEvent> {
    let engine = match crate::download::engine() {
        Ok(engine) => engine,
        Err(message) => return vec![failed("加载下载队列", &message)],
    };
    let rows = engine
        .snapshot()
        .await
        .into_iter()
        .map(|snapshot| DownloadRowData {
            id: snapshot.progress.id.to_string(),
            state: download_state_name(&snapshot.progress.state).to_string(),
            received: snapshot.progress.received,
            total: snapshot.progress.total,
            title: snapshot.title,
            // ㊺轮（Q-P30 A1）：落盘路径（完成行**诚实展示**；客户端**不代开**）。
            dest_path: snapshot.dest_path.clone(),
            error: match &snapshot.progress.state {
                hermitix_net::download::DownloadState::Failed(message) => Some(message.clone()),
                _ => None,
            },
        })
        .collect();
    vec![MediaEvent::DownloadRows {
        rows,
        // ⑳轮（Q-P33）：回传**当前实际生效**限速（kbps；0=不限速）→ UI 回填滑杆。
        limit_kbps: engine.bandwidth_limit_kbps(),
    }]
}

/// 下载状态 → 状态名（纯函数，app 层内联；UI 侧再经 core 判据出中文文案）。
fn download_state_name(state: &hermitix_net::download::DownloadState) -> &'static str {
    use hermitix_net::download::DownloadState;
    match state {
        DownloadState::Queued => "queued",
        DownloadState::Running => "running",
        DownloadState::Paused => "paused",
        DownloadState::Done => "done",
        DownloadState::Failed(_) => "failed",
    }
}

/// 下载任务动作（⑰轮）：暂停 / 恢复 / 取消（engine 能力已具备，⑯轮）。
pub(super) async fn download_action(
    label: &str,
    action: DownloadActionKind,
    id: &str,
) -> Vec<MediaEvent> {
    let engine = match crate::download::engine() {
        Ok(engine) => engine,
        Err(message) => return vec![failed(label, &message)],
    };
    let Some(parsed) = hermitix_net::download::DownloadId::parse(id) else {
        return vec![failed(label, "任务 id 非法")];
    };
    let ok = match action {
        DownloadActionKind::Pause => engine.pause(parsed).await,
        DownloadActionKind::Resume => engine.resume(parsed).await,
        DownloadActionKind::Cancel => engine.cancel(parsed).await,
        // ⑱轮（Q-P28）：续传 = engine 侧重提交同 id（用内存任务参数；url 不出 engine）。
        DownloadActionKind::Retry => engine.retry(parsed).await,
    };
    if ok {
        vec![MediaEvent::PlaybackControl {
            label: label.to_string(),
            message: "已执行".to_string(),
        }]
    } else {
        vec![failed(label, "操作未生效（任务可能已结束）")]
    }
}

/// ⑲轮：**发起下载**（取 presign 直链 → 组装任务 → 提交到全域唯一 engine）。
///
/// 口径：
/// - **用 presign 直链**（`PlayResponse.url`，签名自带鉴权）→ **禁拼 token、不走 proxy**
///   （proxy 是给 mpv 的 Range 代理，需 `?token=`，下载器不能带 Bearer 头）；
/// - **文件名 = id + format**（判据落 core `download_file_name`；**标题不入路径**——
///   标题含非法字符）；
/// - **目录 = `cache/media/`**（遵各域 `cache/<域>/` 约定）；
/// - 标题取本地基线 `display_title()`（与 OSD 片名同源；查不到 → None → **禁编造标题**）。
pub(super) async fn start_download(
    shared: &BridgeShared,
    client: &MediaClient,
    label: &str,
    media_id: &str,
) -> Vec<MediaEvent> {
    // 标题 + 格式：本地基线（与播放 OSD 同源）。
    let (title, format) = {
        let baseline = shared.baseline.lock().unwrap();
        baseline
            .iter()
            .find(|item| item.id == media_id)
            .map(|item| (Some(item.display_title()), item.format.clone()))
            .unwrap_or((None, None))
    };
    // presign 直链（下载用 url；proxy_url 是给 mpv 的，禁用）。
    let opts = hermitix_media::player::PlayOptionsBody::default();
    let play = match hermitix_media::player::request_play(client, media_id, &opts).await {
        Ok(play) => play,
        Err(error) => return vec![failed(label, &error.user_message())],
    };
    // ㊸轮（Q-P31）：**按条目判重**（同一 media_id 的进行中任务 → 拒绝重复入队）。
    // 理由：落盘路径由 `download_file_name(media_id, format)` 派生 → 同条目重复发起会得到**同一
    // dest_path** → 两个任务竞写同一 `.part`/`.part.meta`（域层 `downloads.rs` 注释已明写该竞态）。
    // 判据落 core（唯一真相）；**禁**用标题等弱键兜底（不同条目可能同名 → 误判）。
    let engine = match crate::download::engine() {
        Ok(engine) => engine,
        Err(message) => return vec![failed(label, &message)],
    };
    let snapshots = engine.snapshot().await;
    let existing: Vec<(
        String,
        Option<String>,
        hermitix_core::download::DownloadTaskState,
    )> = snapshots
        .iter()
        .map(|snapshot| {
            let state = match &snapshot.progress.state {
                hermitix_net::download::DownloadState::Queued => {
                    hermitix_core::download::DownloadTaskState::Queued
                }
                hermitix_net::download::DownloadState::Running => {
                    hermitix_core::download::DownloadTaskState::Running
                }
                hermitix_net::download::DownloadState::Paused => {
                    hermitix_core::download::DownloadTaskState::Paused
                }
                hermitix_net::download::DownloadState::Done => {
                    hermitix_core::download::DownloadTaskState::Done
                }
                hermitix_net::download::DownloadState::Failed(_) => {
                    hermitix_core::download::DownloadTaskState::Failed
                }
            };
            (
                snapshot.progress.id.to_string(),
                snapshot.media_id.clone(),
                state,
            )
        })
        .collect();
    if let Some(duplicate) = hermitix_core::download::download_dedup_hit(media_id, &existing) {
        return vec![failed(
            label,
            &hermitix_core::download::download_dedup_message(&duplicate),
        )];
    }
    // 下载目录（cache/media/；与各域 cache/<域>/ 约定同构）。
    let dir = shared.cache_dir.join("media");
    if let Err(error) = tokio::fs::create_dir_all(&dir).await {
        return vec![failed(label, &format!("下载目录创建失败：{error}"))];
    }
    let file_name = hermitix_core::router::download_file_name(media_id, format.as_deref());
    // ㊽轮（Q-P31b 安全底线）：**目标文件已存在 → 发起前就告知**（不覆盖；引擎层另有兜底）。
    // 口径：既有已完成文件**不覆盖**（数据安全）；「是否允许并存重下（另存新文件名）」= 产品语义 → 待裁决。
    let dest_path = dir.join(&file_name);
    if tokio::fs::try_exists(&dest_path).await.unwrap_or(false) {
        return vec![failed(
            label,
            &hermitix_core::download::download_target_exists_message(
                &dest_path.display().to_string(),
            ),
        )];
    }
    let request = hermitix_media::downloads::MediaDownloadRequest {
        url: play.url,
        dest_path: dest_path.clone(),
        priority: hermitix_net::download::DownloadPriority::Background,
        total_bytes: None,
        sha256_expect: None,
        title,
        // ㊸轮（Q-P31）：携带条目 id → 引擎快照可按条目判重（禁标题等弱键兜底）。
        media_id: Some(media_id.to_string()),
    };
    let task_id = hermitix_media::downloads::MediaDownloads::new(engine)
        .submit(&request)
        .await;
    vec![MediaEvent::PlaybackControl {
        label: label.to_string(),
        message: format!("已入队（任务 {task_id}）"),
    }]
}

/// ⑳轮（Q-P27）：**设置下载限速**（kbps；0=不限速）——运行时生效 + 配置持久化。
///
/// 口径：
/// - **运行时生效**：改全域唯一 engine 的令牌桶速率（已在途任务下一次 acquire 即按新速率）；
/// - **配置持久化**：写 `[network] bandwidth_limit_kbps`（**唯一持久化位置**；禁第二份真相）；
/// - 写配置失败 → **回滚运行时值**（保持「运行时与持久化一致」，不留分裂态）。
pub(super) fn set_download_limit(
    store: &Rc<RefCell<ConfigStore>>,
    label: &str,
    kbps: u32,
) -> Vec<MediaEvent> {
    let engine = match crate::download::engine() {
        Ok(engine) => engine,
        Err(message) => return vec![failed(label, &message)],
    };
    let previous = engine.bandwidth_limit_kbps();
    engine.set_bandwidth_limit_kbps(kbps);
    let saved = store
        .borrow_mut()
        .save_download_bandwidth_limit_kbps(Some(kbps));
    if let Err(error) = saved {
        // 写盘失败 → 回滚运行时值（不留下「运行时已改、配置未存」的分裂态）。
        engine.set_bandwidth_limit_kbps(previous);
        return vec![failed(label, &format!("限速配置保存失败：{error}"))];
    }
    vec![MediaEvent::PlaybackControl {
        label: label.to_string(),
        message: if kbps == 0 {
            "已取消限速".to_string()
        } else {
            format!("限速已设为 {kbps} kbps")
        },
    }]
}

/// 下载动作种类（app 层内部枚举；请求族在 UI 层）。
#[derive(Debug, Clone, Copy)]
pub(super) enum DownloadActionKind {
    /// 暂停。
    Pause,
    /// 恢复。
    Resume,
    /// 取消。
    Cancel,
    /// ⑱轮：续传（失败态专属；重试同 id 任务）。
    Retry,
}

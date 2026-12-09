//! 媒体下载队列桥（rule-22 按主题拆分；app/src/media.rs 母册留指针）。
//!
//! 内容：下载队列加载（快照 → UI 自持结构）+ 暂停/恢复/取消/续传四个动作。
//!
//! 关键口径：
//! - 数据源 = **全域唯一** engine（app/src/download.rs，⑯轮进程级单例）；
//! - 快照**不含 url**（presign 签名禁入 UI）；**含标题**（⑱轮 Q-P29，标题非敏感）；
//! - **续传**：上层只传 id → engine 用**内存中的任务参数**重提交同 id（⑱轮 Q-P28，
//!   url 不出 engine，禁持久化天然满足）；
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
            error: match &snapshot.progress.state {
                hermitix_net::download::DownloadState::Failed(message) => Some(message.clone()),
                _ => None,
            },
        })
        .collect();
    vec![MediaEvent::DownloadRows { rows }]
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
    // 下载目录（cache/media/；与各域 cache/<域>/ 约定同构）。
    let dir = shared.cache_dir.join("media");
    if let Err(error) = tokio::fs::create_dir_all(&dir).await {
        return vec![failed(label, &format!("下载目录创建失败：{error}"))];
    }
    let file_name = hermitix_core::router::download_file_name(media_id, format.as_deref());
    let request = hermitix_media::downloads::MediaDownloadRequest {
        url: play.url,
        dest_path: dir.join(file_name),
        priority: hermitix_net::download::DownloadPriority::Background,
        total_bytes: None,
        sha256_expect: None,
        title,
    };
    let engine = match crate::download::engine() {
        Ok(engine) => engine,
        Err(message) => return vec![failed(label, &message)],
    };
    let task_id = hermitix_media::downloads::MediaDownloads::new(engine)
        .submit(&request)
        .await;
    vec![MediaEvent::PlaybackControl {
        label: label.to_string(),
        message: format!("已入队（任务 {task_id}）"),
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

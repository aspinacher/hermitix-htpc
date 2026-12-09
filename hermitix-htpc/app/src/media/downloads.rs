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

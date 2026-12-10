//! 媒体域事件 → 壳层日志面板文案（㊿+11轮 · Q-P53 日志覆盖面；rule-22 按主题拆分）。
//!
//! 背景（用户实测「日志窗口不显示日志」）：
//! - net 层用 `tracing`（debug/info/warn）→ **不进 UI 日志面板**（两套日志体系分离）；
//! - 壳层 `LogPanel` 只收**壳层动作**日志（导航/检索/保存/探测）→ **媒体域事件全部缺席**。
//!
//! 本模块口径：
//! - **纯函数**：事件 → `(LogLevel, 文案)`；**不关心的事件返回 None**（禁刷屏）；
//! - **高频事件不记**（如 `PlaybackState` 每秒/每次 seek 都来 → 禁逐条入日志）；
//! - 文案只含**已有事实**（禁编造）；
//! - 壳层**另订阅一份** `events_receiver`（async_channel 的 Receiver 可 clone → 广播语义，
//!   页面照旧消费自己的那份）→ **零 app 改动、零 MediaPageContext 改动**。

use super::types::MediaEvent;
use crate::log_panel::LogLevel;

/// 媒体事件 → 日志行（纯函数；None = 不记）。
pub fn media_event_log_line(event: &MediaEvent) -> Option<(LogLevel, String)> {
    match event {
        MediaEvent::Failed { request, message } => Some((
            LogLevel::Warn,
            format!("媒体请求失败 · {request}：{message}"),
        )),
        MediaEvent::PlaybackControl { label, message } => {
            Some((LogLevel::Info, format!("媒体提示 · {label}：{message}")))
        }
        MediaEvent::Loaded { .. } => Some((LogLevel::Info, "媒体库已加载".to_string())),
        MediaEvent::DetailLoaded { .. } => Some((LogLevel::Info, "媒体详情已加载".to_string())),
        MediaEvent::BookmarksLoaded { bookmarks, .. } => Some((
            LogLevel::Info,
            format!("书签已加载（{} 条）", bookmarks.len()),
        )),
        MediaEvent::VersionsLoaded { versions, .. } => Some((
            LogLevel::Info,
            format!("版本已加载（{} 条）", versions.len()),
        )),
        MediaEvent::ChaptersLoaded { chapters, .. } => Some((
            LogLevel::Info,
            format!("章节已加载（{} 条）", chapters.len()),
        )),
        MediaEvent::TranscodeTasks { tasks } => Some((
            LogLevel::Info,
            format!("转码任务已刷新（{} 项）", tasks.len()),
        )),
        MediaEvent::DownloadRows { rows, .. } => Some((
            LogLevel::Info,
            format!("下载队列已刷新（{} 项）", rows.len()),
        )),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 失败事件必须入日志（正例：含请求与原因）。
    #[test]
    fn failed_event_becomes_warn_line() {
        let event = MediaEvent::Failed {
            request: "加载媒体库".to_string(),
            message: "服务端不可达".to_string(),
        };
        let (level, text) = media_event_log_line(&event).expect("失败事件必须入日志");
        assert_eq!(level, LogLevel::Warn);
        assert!(text.contains("加载媒体库"), "{text}");
        assert!(text.contains("服务端不可达"), "{text}");
    }

    /// 高频/无关事件不记（反例：禁逐条刷屏）。
    #[test]
    fn noisy_events_are_not_logged() {
        let event = MediaEvent::PlaybackState {
            playing: true,
            media_id: Some("m1".to_string()),
            position_secs: Some(12),
            duration_secs: Some(60),
            cache_secs: None,
            buffering: Some(false),
        };
        assert!(
            media_event_log_line(&event).is_none(),
            "高频播放状态禁逐条入日志"
        );
    }
}

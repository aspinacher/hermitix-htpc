//! 媒体音频控制桥（rule-22 按主题拆分；app/src/media.rs 母册留指针）。
//!
//! 内容：音量步进（↑↓）· 静音翻转（M）· 全屏切换（F）——㉒轮能力侧 + ㉓轮键位接入。
//!
//! 关键口径：
//! - **命令即事实**：域层自持音量/静音态（成功才置态）→ app 回传**真值**
//!   （`MediaEvent::AudioState`）→ UI **不猜、不解析 message 文本**；
//! - **全屏不回显客户端态**：mpv 是外挂进程自有窗口（架构 A2:50）→ 客户端**无窗口句柄**
//!   → 只能给**人读反馈**，**禁显示**「全屏中/窗口」标签（禁造假状态，Q-P36）。

use super::*;

/// 音量步进（㉒轮 · Q-P21；F4 键位 ↑↓；步长 5%，夹 0~100）。
///
/// 无会话 → 显式失败（禁静默）；域层 `adjust_volume` 内部夹边并回显生效值。
pub(super) async fn adjust_volume(
    shared: &BridgeShared,
    label: &str,
    delta: i32,
) -> Vec<MediaEvent> {
    let taken = shared.mpv_session.lock().unwrap().take();
    let Some(mut session) = taken else {
        return vec![failed(label, "无播放会话（请先播放）")];
    };
    let outcome = session.adjust_volume(delta).await;
    // ㉓轮（Q-P35）：成功后回传**音频态真值**（音量 + 静音；结构化事件）。
    let audio_state = outcome
        .as_ref()
        .ok()
        .map(|_| (session.volume(), session.is_muted()));
    *shared.mpv_session.lock().unwrap() = Some(session);
    match outcome {
        Ok(volume) => vec![
            MediaEvent::PlaybackControl {
                label: label.to_string(),
                message: format!("{volume}%"),
            },
            MediaEvent::AudioState {
                volume,
                muted: audio_state.map(|(_, muted)| muted).unwrap_or(false),
            },
        ],
        Err(message) => vec![failed(label, &message)],
    }
}

/// 音量**绝对设置**（㊻轮 · Q-P42；播放器页音量滑杆；0~100 百分比）。
///
/// 口径：命令即事实（mpv `set volume N`）→ 成功才回**真值**（`AudioState`）；
/// 无会话 → 显式失败（禁静默）。滑杆浮点 → 整数由 core 判据转换（**禁 UI 自行换算**）。
pub(super) async fn set_volume(shared: &BridgeShared, label: &str, volume: u8) -> Vec<MediaEvent> {
    let taken = shared.mpv_session.lock().unwrap().take();
    let Some(mut session) = taken else {
        return vec![failed(label, "无播放会话（请先播放）")];
    };
    let outcome = session.set_volume(volume.min(100)).await;
    let audio_state = outcome
        .as_ref()
        .ok()
        .map(|_| (session.volume(), session.is_muted()));
    *shared.mpv_session.lock().unwrap() = Some(session);
    match outcome {
        Ok(()) => vec![
            MediaEvent::PlaybackControl {
                label: label.to_string(),
                message: format!("{volume}%"),
            },
            MediaEvent::AudioState {
                volume: audio_state.map(|(volume, _)| volume).unwrap_or(volume),
                muted: audio_state.map(|(_, muted)| muted).unwrap_or(false),
            },
        ],
        Err(message) => vec![failed(label, &message)],
    }
}

/// 翻转静音（㉒轮 · Q-P21；F4 键位 M）。
///
/// mpv `set mute` 是**设值**语义 → 域层自持当前态并翻转（命令即事实，同 `paused` 范式）。
pub(super) async fn toggle_mute(shared: &BridgeShared, label: &str) -> Vec<MediaEvent> {
    let taken = shared.mpv_session.lock().unwrap().take();
    let Some(mut session) = taken else {
        return vec![failed(label, "无播放会话（请先播放）")];
    };
    let outcome = session.toggle_muted().await;
    let audio_state = outcome
        .as_ref()
        .ok()
        .map(|_| (session.volume(), session.is_muted()));
    *shared.mpv_session.lock().unwrap() = Some(session);
    match outcome {
        Ok(muted) => vec![
            MediaEvent::PlaybackControl {
                label: label.to_string(),
                message: if muted {
                    "已静音"
                } else {
                    "已取消静音"
                }
                .to_string(),
            },
            MediaEvent::AudioState {
                volume: audio_state.map(|(volume, _)| volume).unwrap_or(0),
                muted,
            },
        ],
        Err(message) => vec![failed(label, &message)],
    }
}

/// 切换字幕**可见性**（⑯轮 · Q-P21-C；F4 键位 C「字幕开关/循环」）。
///
/// mpv `set sub-visibility` 是**设值**语义 → 域层自持当前态并翻转（命令即事实，同 `muted` 范式）；
/// 翻转后**回读**（`sub-visibility` + `track-list`）→ 回**结构化事件**（UI 不猜、不解析文本）。
pub(super) async fn toggle_subtitle(shared: &BridgeShared, label: &str) -> Vec<MediaEvent> {
    let taken = shared.mpv_session.lock().unwrap().take();
    let Some(mut session) = taken else {
        return vec![failed(label, "无播放会话（请先播放）")];
    };
    let outcome = session.toggle_subtitle_visible().await;
    // 回读（真相源）：可见性 + 轨统计（未知 → None，禁猜）。
    let (visible, tracks) = if outcome.is_ok() {
        session.subtitle_state().await
    } else {
        (None, None)
    };
    *shared.mpv_session.lock().unwrap() = Some(session);
    match outcome {
        Ok(_) => vec![MediaEvent::SubtitleState {
            visible,
            current: tracks.map(|tracks| tracks.current).unwrap_or(None),
            total: tracks.map(|tracks| tracks.total),
        }],
        Err(message) => vec![failed(label, &message)],
    }
}

/// 切换全屏（㉒轮 · Q-P21；F4 键位 F；mpv 窗口自有全屏）。
///
/// mpv `cycle fullscreen` **自带切换** → 域层**不自持态**（禁造多余状态）；
/// 客户端**无 mpv 窗口句柄** → **不回显客户端全屏态**（禁造假状态，Q-P36）。
pub(super) async fn toggle_fullscreen(shared: &BridgeShared, label: &str) -> Vec<MediaEvent> {
    let taken = shared.mpv_session.lock().unwrap().take();
    let Some(mut session) = taken else {
        return vec![failed(label, "无播放会话（请先播放）")];
    };
    let outcome = session.toggle_fullscreen().await;
    // ㉔轮（Q-P36）：**回读** mpv 全屏态（真相源；None=未知，不自持、不假状态）。
    let fullscreen = if outcome.is_ok() {
        session.fullscreen_state().await
    } else {
        None
    };
    *shared.mpv_session.lock().unwrap() = Some(session);
    match outcome {
        Ok(()) => vec![
            MediaEvent::PlaybackControl {
                label: label.to_string(),
                message: hermitix_core::router::fullscreen_display_text(fullscreen),
            },
            MediaEvent::FullscreenState { fullscreen },
        ],
        Err(message) => vec![failed(label, &message)],
    }
}

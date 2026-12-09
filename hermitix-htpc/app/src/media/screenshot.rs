//! 播放截图桥接（rule-22 按主题拆分；app/src/media.rs 母册留指针）。
//!
//! 内容：S 键截图（mpv `screenshot-to-file`）→ 文件真出现才报成功 → 回路径。
//!
//! 关键口径：
//! - **命令成功 ≠ 文件已写**（mpv 异步写文件）→ 本模块**轮询等文件出现**
//!   （间隔 100ms，上限 3s）→ 出现才报成功；超时 → **显式失败**（禁假成功）；
//! - 落盘目录 `cache/media/screenshots/`（media 域缓存树下；**禁**落工作区外）；
//! - 文件名判据落 **core**（`screenshot_file_name`：去路径分隔符 + 时间戳防覆盖）；
//! - **只报路径，不做预览**（方案未要求 + 禁假画面）。

use super::*;

/// 截图目录名（相对 `cache/media/`）。
pub(super) const SCREENSHOT_DIR: &str = "screenshots";

/// 等待截图文件出现的**轮询上限**（次数；100ms × 30 = 3s）。
const WAIT_ATTEMPTS: usize = 30;
/// 轮询间隔（毫秒）。
const WAIT_INTERVAL_MS: u64 = 100;

/// ⑰轮（Q-P21-S）：截图（**文件真出现才报成功**）。
pub(super) async fn take_screenshot(shared: &BridgeShared, label: &str) -> Vec<MediaEvent> {
    let Some(media_id) = shared.playing_media_id.lock().unwrap().clone() else {
        return vec![failed(label, "无播放会话（请先播放）")];
    };
    let dir = shared.cache_dir.join("media").join(SCREENSHOT_DIR);
    if let Err(error) = tokio::fs::create_dir_all(&dir).await {
        return vec![failed(label, &format!("创建截图目录失败：{error}"))];
    }
    // 时间戳（毫秒）→ 同秒多次截图**不覆盖**（core 判据）。
    let millis = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_millis())
        .unwrap_or(0);
    let file_name = hermitix_core::router::screenshot_file_name(&media_id, &millis.to_string());
    let path = dir.join(file_name);
    let path_text = path.to_string_lossy().to_string();

    let taken = shared.mpv_session.lock().unwrap().take();
    let Some(mut session) = taken else {
        return vec![failed(label, "无播放会话（请先播放）")];
    };
    let outcome = session.screenshot_to_file(&path_text).await;
    *shared.mpv_session.lock().unwrap() = Some(session);
    if let Err(message) = outcome {
        return vec![failed(label, &message)];
    }

    // 等文件真出现（mpv 异步写；**禁**「命令发出即报成功」）。
    for _ in 0..WAIT_ATTEMPTS {
        if tokio::fs::metadata(&path).await.is_ok() {
            return vec![MediaEvent::PlaybackControl {
                label: label.to_string(),
                message: path_text,
            }];
        }
        tokio::time::sleep(std::time::Duration::from_millis(WAIT_INTERVAL_MS)).await;
    }
    vec![failed(label, "截图未生成（mpv 未写出文件）")]
}

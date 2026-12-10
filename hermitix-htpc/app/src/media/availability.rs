//! 播放器可用性探测（rule-22 按主题拆分；app/src/media.rs 母册留指针）。
//!
//! 内容：启动时探测 **mpv 可执行**是否存在 → 广播 `PlayerAvailability`（结构化事实）。
//!
//! 关键口径：
//! - 探测能力**复用域层现成** `player::discover::resolve_mpv_path()`（env `HERMITIX_MPV`/`HERMIT_MPV`
//!   → 常见安装目录 → PATH）→ **零新机制**；
//! - **启动探测一次**（mpv 路径是启动期环境事实；装完需重启 app 才可见 → 禁每次播放都探 FS）；
//! - 「有无 mpv」是**结构化事实** → 走事件（**禁**由 UI 解析错误文本反推）；
//! - 缺失文案判据落 **core**（`mpv_missing_notice_text`），app 只送事实。

use super::*;

/// ⑳七轮（Q-P14 前半段）：启动探测 mpv 可用性 → 广播结构化事件。
///
/// 2026-07-10（㊿+9轮 真机启动修复）：**去 runtime 依赖**。
/// 旧实现用 `tokio::runtime::Handle::current()` → 在 **GTK 主线程（无 Tokio runtime）** 调用
/// → panic「there is no reactor running」→ **release 启动即崩**。
/// 探测本就是**同步**文件系统查询（`resolve_mpv_path`），**无需异步** → 直接同步探测 + 同步广播。
pub(super) fn probe_player_availability(events_sender: async_channel::Sender<MediaEvent>) {
    let mpv_available = hermitix_media::player::discover::resolve_mpv_path().is_some();
    let _ = events_sender.send_blocking(MediaEvent::PlayerAvailability { mpv_available });
}

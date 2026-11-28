//! guard（M3-b 执行侧，施工中：media-play-worker）：GPU/Audio Guard 接线（布局稿 §4.1）。
//! 仲裁走 core::guard（02 §5.1/02-529；core 禁 use gtk 的纯所有权表）；
//! MED-18 影院模式 force_acquire(Audio) 后到者胜，500ms 宽限耗尽降级共享（禁 panic）。

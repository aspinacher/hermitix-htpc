//! music.player：播放器业务模块（MUS-15/16 + MED-18 插桩，M6-c 派工，stub 预置）。
//!
//! 范围（派工单口径，源=契约盘点.md + 01 卷 §4.4/SC-09 + 05 卷 §4.1 音频裁决族）：
//! - 流播：GET /api/music/track/{id}/stream 回 **presign JSON** {trackId,url,expiresInSeconds}
//!   ——非 206 二进制，Range 由客户端对 S3 直链自理；字节拉取经 net::download::DownloadEngine
//!   （B1 全域唯一下载实现，media downloads 同款）；曲目不存在 404；
//! - 时长兜底：T-MUS-08 扫描不写入 duration_seconds→本地解析兜底（格式探测，禁臆造端点）；
//! - 歌词 MUS-15（Must）：LRC 双轨兜底（embedded 内嵌标签 / sidecar 同目录 .lrc，lyrics_cache
//!   表 source CHECK 闭集、offset_ms 校准）；CaptionSync 模式复用（复用 VIS-16 模式≠crate 依赖）；
//!   无歌词资源不遮挡界面（FM-MUS-15 同步误差 ≤300ms 口径）；
//! - MUS-16 输出设备切换（Should 设备切换 / Won't WASAPI 独占；位完美口径=Q3 已终签裁剪、
//!   仅 AudioExclusiveGuard 插桩点）；切设备 ≤3s 同进度续播（SC-09）；
//! - MED-18 音频互斥正解=05 §4.1「影院 vs 音乐，force_acquire 后到者胜、降级共享+通知、
//!   退出恢复无爆音」——跨域 Guard 交互归 app/guard 层，本模块仅插桩点；
//! - BackgroundAudioSession 收敛 app 层（F12 裁决，本模块不持会话）。
//! 范本：hermitix-media src/player.rs+downloads.rs+guard.rs（M3-b）、hermitix-vision src/viewer.rs（M4-c）。

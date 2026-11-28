//! transcode（M3-b 执行侧，施工中：media-play-worker）：服务端按需转码（02 选型表行 15 兜底）。
//! 契约锚点：04 §4.1 media 转码端点组；状态机五态已落 media.db（M3-a media_transcode_tasks，
//! 非法 transition 由 CHECK 拒）。

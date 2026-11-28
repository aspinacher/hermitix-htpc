//! player（M3-b 执行侧，施工中：media-play-worker）：mpv 外挂进程播放（02 选型表行 15）。
//! 契约锚点：04 §4.1 POST /api/media/{id}/play → presign/proxy_url（mpv 无法带 Bearer，
//! proxy_url 拼 ?token= 走 AuthMode::QueryToken）；旧仓 player.rs 候选链 + 续播解析拍平参考。

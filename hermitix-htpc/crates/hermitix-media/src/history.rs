//! history（M3-b 读侧，施工中：media-lib-worker）：观看记录/续播进度。
//! 契约锚点：04 §4.1 GET /api/media/{id}/history（limit 制默认 50，D-MEDIA-04 域内双轨，
//! 非 page/size）；进度双写=服务端 + media.db 本地缓存（03 §4.1 watched/last_position）。

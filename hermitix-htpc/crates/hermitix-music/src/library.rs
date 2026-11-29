//! music.library：曲库读侧业务模块（MUS-01/02/04，M6-c 派工，stub 预置）。
//!
//! 范围（派工单口径，源=领域细分/音乐领域/契约盘点.md 14 注册路由 + 01 卷 §4.4）：
//! - 三级浏览镜像读：artists → albums → tracks（GET /api/music/artists、/artists/{id}/albums、
//!   /albums/{id}/tracks，data=[…] 平铺数组、ORDER BY name / track_no,title、空白 id→400）；
//! - q 检索：GET /api/music/tracks（limit 默认 50 clamp 1..500、offset 默认 0、无 total，
//!   滚动翻页以空批/短批终止 D-TRACK-01 同款口径）；search 全库可见无 user_id 过滤（D-MUS-01 照发）；
//! - favorites：GET /api/music/favorites（联查 favorite_time ORDER BY created_at DESC）；
//! - scan：POST /api/music/scan **同步**回 {prefix,objects,added,refreshed,skipped}（非 202 异步；
//!   与 vision {paths?}→{started} 不同构，投影写入 music_scan_state 单行表）；
//! - items 视图聚合读口（COM-04/11 六列契约）。
//!
//! 镜像刷新=迁移通道 A（/tracks 分页 upsert 入 music_track_cache）；本地优先读、
//! 服务端 MySQL+S3=真相（14:26 裁决）。MUS-04 评分/标签 planned 端点不在本模块闭合
//! （rating 本地兜底列 0~5 不由服务端承载，写入口归调用方）。
//! 范本：hermitix-media src/library.rs（M3-b）、hermitix-vision src/timeline.rs（M4-c）。

//! timeline（M4-c，vision-lib-worker 施工）：时间线=年月分组网格/多维筛选/多选批量。
//! 页面 vision.timeline｜功能点 VIS-01/02/23｜契约锚点 04 §4.2 vision 组（dates GET+
//! photos GET，limit 1..500 默认 60+offset 无 total，T-VIS-01/03）+03 §4.2 vision.db。
//! 本地口径（14:26）：服务端 MySQL+S3=真相，本模块经 db photos 仓储做缓存镜像投影
//! （favorite 本地置顶列/favorite 服务端无实证）；分组标题按 taken_at 日粒度本地聚合。

//! hermitix-vision：图片/视觉域客户端（M4-a 起落地）。
//! db：vision.db 本地全缓存层（14:26 裁决：本地 SQLite 全缓存化、服务端 MySQL+S3=唯一真相；
//! 本层只做服务端投影的本地读模型，含 VIS-35 软删三列与 EXIF 六列客户端本地解析）。
//! client（M4-b）：net 收敛态门面（通用动词 + stream_get 原图裸字节拉流 + auth + discovery），
//! 面向 M4-c 业务七模块（timeline/viewer/slideshow/albums/categories/trash/upload）。
//! R1/R2 依赖白名单由 xtask conflicts 把关。

pub const CRATE_NAME: &str = "hermitix-vision";

pub mod client;
pub mod db;

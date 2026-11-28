//! hermitix-vision：图片/视觉域客户端（M4-a 起落地）。
//! db：vision.db 本地全缓存层（14:26 裁决：本地 SQLite 全缓存化、服务端 MySQL+S3=唯一真相；
//! 本层只做服务端投影的本地读模型，含 VIS-35 软删三列与 EXIF 六列客户端本地解析）。
//! R1/R2 依赖白名单由 xtask conflicts 把关。

pub const CRATE_NAME: &str = "hermitix-vision";

pub mod db;

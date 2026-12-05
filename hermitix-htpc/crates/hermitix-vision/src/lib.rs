//! hermitix-vision：图片/视觉域客户端（M4-a db 缓存层 / M4-b client 层 / M4-c 业务层）。
//! db：vision.db 本地全缓存层（14:26 裁决：本地 SQLite 全缓存化、服务端 MySQL+S3=唯一真相；
//! 本层只做服务端投影的本地读模型，含 VIS-35 软删三列与 EXIF 六列客户端本地解析）。
//! client：net 收敛态门面（通用动词 + stream_get 裸字节拉流 + auth + discovery）。
//! 业务七模块（docs/交付方案/系统架构/代码目录与文件布局.md §4.2）：timeline/viewer/
//! slideshow/albums/categories/trash/upload + heic（VIS-15 WIC 转码）。
//! R1/R2 依赖白名单由 xtask conflicts 把关。

pub const CRATE_NAME: &str = "hermitix-vision";

/// SQLite 池类型再导出（app 桥持有 OnceCell<SqlitePool>；media 同款范式）。
pub use sqlx::SqlitePool;

pub mod albums;
pub mod categories;
pub mod client;
pub mod db;
pub mod heic;
pub mod slideshow;
pub mod timeline;
pub mod trash;
pub mod upload;
pub mod viewer;

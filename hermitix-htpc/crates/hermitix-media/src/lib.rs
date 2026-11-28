//! hermitix-media（M3-a：db 缓存层已落地；业务/client 归 M3-b，R1/R2 依赖白名单由 xtask conflicts 把关）。

pub mod db;

pub const CRATE_NAME: &str = "hermitix-media";

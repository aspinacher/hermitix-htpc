//! hermitix-media（M3-a：db 缓存层；M3-b：业务七模块 + client/auth/discovery；
//! M3-c：sync 同步器收官，R1/R2 依赖白名单由 xtask conflicts 把关）。
//!
//! M3-b 模块图（布局稿 §4.1 media；19 端点契约源=04 §4.1 media 组）：
//! - `client`：AuthAdapter（Raw 信封）+ pair/login + mDNS 薄化（范本 lobby client）
//! - `library`/`detail`/`history`：读侧（列表分页 / 详情 / 观看记录 limit 制）
//! - `player`/`transcode`/`downloads`/`guard`：执行侧（mpv 外挂 / 转码 / 下载 / AudioExclusive 插桩）
//! - `sync`：M3-c 同步器（media_mark push-only 单实体；unknown entity=等待服务端注册语义）

pub mod client;
pub mod db;
pub mod detail;
pub mod downloads;
pub mod feedback;
pub mod guard;
pub mod history;
pub mod library;
pub mod manage;
pub mod player;
pub mod sync;
pub mod transcode;

pub const CRATE_NAME: &str = "hermitix-media";

/// SQLite 池 facade 重导出（批次 C-1：app 媒体桥 OnceCell 命名池类型所需——
/// app 不直依赖 sqlx，池类型经域 crate 出口暴露）。
pub use sqlx::SqlitePool;

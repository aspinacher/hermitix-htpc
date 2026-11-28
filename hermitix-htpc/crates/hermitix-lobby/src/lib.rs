//! hermitix-lobby（游戏大厅域客户端，M2 拍平迁入态）。
//!
//! 模块树（02 §2.3 修订行：旧 hermit-* 九 crate 拍平为 crate 内子模块）：
//! - `db`：SQLite 数据层（M2-a 已迁入；sqlx 两步走首发，藏 trait LobbyDb，W4+ rusqlite 重写）
//! - `core`：旧 hermit-core 折入（dto/error/catalog/redact）
//! - `scanner` / `emulator` / `metadata` / `steam` / `sync`：旧 hermit-scanner/emulator/metadata/steam/sync 折入
//! - `client`：旧 hermit-client 的 net 收敛适配层（reqwest/mdns-sd/tungstenite 按 B1 禁，经 hermitix-net）
//!
//! 依赖纪律：xtask B3「sqlx 仅 lobby 例外」+ R2 域白名单 27 项；B1 禁 reqwest/mdns_sd/tungstenite。

pub const CRATE_NAME: &str = "hermitix-lobby";

pub mod client;
pub mod core;
pub mod db;
pub mod emulator;
pub mod metadata;
pub mod scanner;
pub mod steam;
pub mod sync;

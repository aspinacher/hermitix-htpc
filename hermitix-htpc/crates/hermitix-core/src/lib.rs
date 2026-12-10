//! hermitix-core：跨层纯 Rust 契约（无 GTK、无网络、无 SQL）。

pub mod audio;
pub mod bookmark;
pub mod channel;
pub mod chapter;
pub mod config;
pub mod diagnostic;
pub mod download;
pub mod export;
pub mod guard;
pub mod leak;
pub mod profile;
pub mod router;
pub mod tmp;
pub mod updater;

pub const CRATE_NAME: &str = "hermitix-core";

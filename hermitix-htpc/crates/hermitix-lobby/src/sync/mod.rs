//! 同步客户端引擎（T-E3-03/04）：outbox 补传、增量拉取、幂等应用、WS 触发。
//! M2 拍平 + #109 服务端实测契约重写（S1 级缺陷修正，替旧 hermit-sync 线格式）：
//! - push：`POST /api/sync/push` 体 `{device_id, changes, force}`；changes 项
//!   `{entity, entity_id, op, version, payload}`——**实体名单数白名单**
//!   （game/favorite/tag/game_tag/emulator_profile，LobbySyncService.SUPPORTED_ENTITIES），
//!   payload 键 **snake_case**；响应 `{applied, rejected, rejects: Vec<String>}`。
//! - pull：`GET /api/sync/pull?cursor&limit` 响应 `{entities: map, cursor}`；
//!   cursor<=0 **全量快照**（复数桶 games/favorites/tags/game_tags/emulator_profiles + 空
//!   changes，桶行键 camelCase）；cursor>0 **增量**（仅 `changes=[JournalRow]`，camelCase，
//!   `payload` 为 JSON 字符串需二次 parse，键本就 snake_case）。
//! - 游标：`sync_state` 单行 '*' 承载 journal 水位（03 §3.4：只增不回退 + full_resync 全量重拉，
//!   替旧 `app_settings.sync_cursor` 标量）；outbox 重试预算 attempts/last_error（03 §5.1：
//!   退避 1s→5s→30s→5min，attempts 累计 8 次入 dead-letter `pushed=-1`）。
//!
//! B1：HTTP 经 `crate::client::AuthAdapter`（hermitix-net ApiClient），WS 触发经 hermitix-net
//! `SyncWsClient`（首连同步拨号 + 后台托管），禁 reqwest/tungstenite/mdns_sd 直依赖。
pub mod catalog;

#[allow(unused_imports)]
use serde::Deserialize;
#[allow(unused_imports)]
use sqlx::SqlitePool;
#[allow(unused_imports)]
use std::collections::BTreeMap;
#[allow(unused_imports)]
use std::sync::mpsc;
#[allow(unused_imports)]
use std::sync::{Arc, Mutex};

pub mod downloader;
pub mod engine;
pub mod installer;
pub mod outbox;
pub mod platform;
pub mod push;
/// push 变更线格式（服务端实证 #109）：单数 entity + entity_id + op/version/payload。
/// `updated_at` 仅本地 apply 落库用，push 线不带（服务端按 entity_id/version 定位）。
pub mod shared;
pub mod wire;

pub use engine::{enqueue, SyncEngine};
pub use platform::{local_platform, profile_matches_local_platform};
pub use wire::{ChangeWire, JournalRow, PullResp, PushReq, PushResp};

#[cfg(test)]
mod tests;

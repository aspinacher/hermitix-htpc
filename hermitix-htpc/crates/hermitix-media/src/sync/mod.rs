//! 同步引擎（M3-c，范本 lobby #109 收口口径）：media_mark push-only 单实体。
//! - push：`POST /api/sync/push` 体 `{changes, force}`；changes 项
//!   `{entity, entity_id, op, payload, version}`——实体名单数（media 登记实体=
//!   media_mark），payload 键 snake_case、delete 墓碑为空对象；响应
//!   `{applied, rejected, rejects: Vec<String>}`（rejects 为字符串数组）。
//! - pull：`GET /api/sync/pull?cursor&limit` 响应 `{entities, cursor}` 双模式：
//!   cursor<=0 全量快照（复数桶 games/favorites/tags/game_tags/emulator_profiles，
//!   桶行 camelCase）+ cursor>0 增量（`changes=[JournalRow]`，camelCase，payload
//!   为 JSON 字符串需二次 parse，键本就 snake_case）。
//! - 游标：`sync_state` 单行（entity_type='media_mark'，0002 迁移）只增不回退；
//!   full_resync=1 → 下一轮 cursor=0 全量重拉，成功后清标志、游标不清零。
//! - 重试预算（03 §5.1）：attempts 阶退避（1s→5s→30s→5min），8 次入 dead-letter
//!   `pushed=-1`；**unknown entity 特判**：attempts 不动 + last_error 记因、永驻
//!   pending——media_mark 服务端未注册，拒收=等待注册语义（office 域 ADR-OFF-01
//!   同款先例），8 次 dead-letter 只对真校验类 reject 计数。
//! - push-only：pull 侧只记游标 + 预留桶分发（服务端 entities 未注册 media_marks
//!   桶 → 本地落地留 TODO，D-MEDIA-SYNC-02，禁臆造 media_marks 落地逻辑）。
//!
//! B1：HTTP 经 `crate::client::MediaClient`（hermitix-net ApiClient，Bearer 由
//! TokenStore 内部注入），禁 reqwest 直依赖；WS 触发留 TODO（本批不接线）。
pub mod push;

#[allow(unused_imports)]
use std::collections::HashMap;
#[allow(unused_imports)]
use std::sync::atomic::{AtomicU64, Ordering};
pub use std::sync::Arc;
#[allow(unused_imports)]
use std::time::Duration;

#[allow(unused_imports)]
use serde::Deserialize;
#[allow(unused_imports)]
use sqlx::SqlitePool;

#[allow(unused_imports)]
use hermitix_net::Queue;

pub use crate::client::{MediaClient, MediaError};
#[allow(unused_imports)]
use crate::db::outbox::{self, OutboxEntry};

pub mod engine;
pub mod pipeline;
pub mod wire;

pub use engine::SyncEngine;
pub use pipeline::{
    apply_pull, backoff_cycles, camel_key, camel_to_snake, normalize_snapshot, parse_mark_change,
    plan_incremental, reject_reason_for, should_full_resync, singular_of,
};
pub use wire::{ChangeWire, JournalRow, MarkPlan, PullEntities, PullResp, PushReq, PushResp};

pub(crate) const DEAD_LETTER_AFTER: i64 = 8;

/// `sync_state` 游标行键（0002 迁移 PK=entity_type，对齐 media outbox 口径；
/// media 单实体同步——journal 游标水位承载于 media_mark 行）。
pub(crate) const CURSOR_ENTITY: &str = "media_mark";

/// 待推批次上限（与服务端 limit 口径一致的保守值）。
pub(crate) const BATCH_LIMIT: i64 = 500;

/// pull limit（query 固定值）。
pub(crate) const PULL_LIMIT: &str = "500";

/// 轮询间隔（3s；退避窗口按 3s/轮折算：1s→5s→30s→5min ≈ 1/2/10/100 轮）。
pub(crate) const POLL_INTERVAL: Duration = Duration::from_secs(3);

#[cfg(test)]
mod tests;

//! mirror（M5-c，LRN-19/08）：学习数据镜像同步业务层（全量拉取 + LWW 合并 + outbox drain 编排）。
//!
//! 契约锚（docs/需求文档/领域细分/学习领域/契约盘点.md）：
//! - G8 无 learn 专用同步端点 → **全量拉取 + LWW 合并**近似（服务端按 userId 隔离天然支持）；
//!   收敛 ≤5min 验收限定数据量 <2000 卡/单 Profile（超量退化提示不假承诺）。
//! - LRN-19 Must（带阻塞条件）：复用 LOB-27 游标 outbox 模式（不新建同步协议）；
//!   离线 24h 操作重连 5min 内收敛；同卡并发两条评语均保留（ReviewLog append）。
//! - LWW：(server_rev, updated_at) 较新者胜；**时间戳同源按 clientId tie-break 可复现**
//!   （本地双态合并的确定性由纯函数保证，单测覆盖 tie-break）。
//! - 拉取不压未同步本地写：outbox pending（未 pushed）行在 merge 时本地优先保留，
//!   drain 成功后再以服务端终态覆盖校准（v1.1：服务端 recompute 终态权威）。
//! - T-LEARN-05：LMS 13 表（course/chapter/lesson/...）**只拉不写**——服务端零端点，
//!   镜像拉取管线对 LMS 表留扩展点但 v1 不启用（M5 只交记忆卡最小闭环，不挂课程 Must）。
//!
//! 编排顺序（sync_once）：drain outbox（review 双写链）→ 全量拉 decks→per-deck cards
//! → upsert 镜像 → LWW merge 纯函数。sync_outbox 通用件（append/list_pending_entries/
//! mark_entries_pushed）承接非 review 行的同步登记。
//! 验收（LRN-19）：离线 24h 重连收敛 ≤5min（<2000 卡）；tie-break 可复现；pending 不被拉取冲掉。

#[allow(unused_imports)]
use std::cmp::Ordering;
#[allow(unused_imports)]
use std::collections::{HashMap, HashSet};

#[allow(unused_imports)]
use chrono::Utc;
#[allow(unused_imports)]
use hermitix_net::Queue;
#[allow(unused_imports)]
use sqlx::SqlitePool;

#[allow(unused_imports)]
use crate::cards::{self, CardDto};
#[allow(unused_imports)]
use crate::client::{LearnClient, LearnError};
#[allow(unused_imports)]
use crate::db::deck::{self, CardRow, DeckRow};
#[allow(unused_imports)]
use crate::db::outbox::{self, OutboxEntry};
#[allow(unused_imports)]
use crate::decks::{self, DeckDto};
#[allow(unused_imports)]
use crate::review;

pub mod lms;
pub mod lww;
pub mod sync;

#[allow(unused_imports)]
pub use lms::{
    is_lms_entity, lms_pull_plan, lms_write_blocked, pull_scale_hint, LmsPullPlan, GENERIC_SCAN,
    LMS_PULL_ENTITIES, MIRROR_CARD_CAP, V1_WRITABLE_ENTITIES,
};
#[allow(unused_imports)]
pub use lww::{
    compare_lww, decide, merge_cards, protected_card_ids, LwwStamp, MergeChoice, MergePlan,
};
#[allow(unused_imports)]
pub use sync::{
    next_client_seq, pending_generic_writes, register_local_write, sync_once, unsupported_entities,
    SyncOutcome,
};

#[path = "mirror/tests.rs"]
#[cfg(test)]
mod tests;

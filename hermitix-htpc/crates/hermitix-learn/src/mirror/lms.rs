// learn mirror lms plan (rule-22 split)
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
#[allow(unused_imports)]
use chrono::Utc;
#[allow(unused_imports)]
use hermitix_net::Queue;
#[allow(unused_imports)]
use sqlx::SqlitePool;
#[allow(unused_imports)]
use std::cmp::Ordering;
#[allow(unused_imports)]
use std::collections::{HashMap, HashSet};

/// G8 收敛 ≤5min 验收限定的数据量：**<2000 卡/单 Profile**；超量只出退化提示，
/// 不假承诺「5 分钟收敛」（单 Profile 全量拉取的时间下界由卡数与网络决定）。
pub const MIRROR_CARD_CAP: usize = 2_000;

/// sync_outbox 通用件捞取上限（pending 观察口径；v1 停发 push 只堆积不回放）。
pub const GENERIC_SCAN: i64 = 10_000;

/// LMS 13 表（T-LEARN-05：**只拉不写**；镜像管线对 LMS 表留扩展点但 v1 不启用）。
/// 实体名与 03 卷 §4.6 表名逐字一致（顺序=建表顺序）。
pub const LMS_PULL_ENTITIES: &[&str] = &[
    "course",
    "chapter",
    "lesson",
    "lesson_resource",
    "enrollment",
    "lesson_progress",
    "course_member",
    "assignment",
    "submission",
    "exam",
    "question",
    "attempt",
    "answer",
];

/// v1 可写镜像实体（记忆卡族；LMS 13 表不在其内）。
pub const V1_WRITABLE_ENTITIES: &[&str] = &[
    "deck",
    "card",
    "review_log",
    "deck_member",
    "card_deck_link",
];

/// LMS 拉取计划（v1 恒 Disabled：服务端零端点，M5 只交记忆卡最小闭环）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LmsPullPlan {
    /// 不启用（扩展点占位；服务端 learn LMS 端点落地 + ADR-LRN-01 后开拉）。
    Disabled,
}

/// 是否 LMS 实体（只拉不写判定入口；v1 写面白名单见 `V1_WRITABLE_ENTITIES`）。
pub fn is_lms_entity(entity: &str) -> bool {
    LMS_PULL_ENTITIES.contains(&entity)
}

/// LMS 拉取计划（纯函数：v1 全部 Disabled；非 LMS 实体不属本表族）。
pub fn lms_pull_plan(entity: &str) -> LmsPullPlan {
    let _ = entity;
    LmsPullPlan::Disabled
}

/// LMS 是否禁写（纯函数：镜像管线对 LMS 表零写入口=编译期可证，此处给运行期断言用）。
pub fn lms_write_blocked(entity: &str) -> bool {
    is_lms_entity(entity)
}

/// 量级退化提示（纯函数：≥2000 卡单 Profile → 提示降级；<2000 → None=承诺区间内）。
pub fn pull_scale_hint(card_count: usize) -> Option<&'static str> {
    if card_count >= MIRROR_CARD_CAP {
        Some("镜像卡量已达到收敛验收上限（2000 卡/单 Profile），本次同步可能超出 5 分钟收敛承诺，请稍后重试或分批查看")
    } else {
        None
    }
}

// ====== LWW（(server_rev, updated_at) 较新者胜；同源按 client_id tie-break 可复现）=====

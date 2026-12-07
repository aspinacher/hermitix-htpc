// learn mirror lww (rule-22 split)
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

/// LWW 仲裁戳。`server_rev`=版本序（V2 落地前恒 0，不写假值）；
/// `updated_at`=ISO8601 串（本地刷新时刻 / 拉取瞬时，字典序即可比）；
/// `client_id`=写入方标识（None=服务端/镜像缺省，tie-break 视作最小）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LwwStamp {
    pub server_rev: i64,
    pub updated_at: String,
    pub client_id: Option<String>,
}

impl LwwStamp {
    /// 拉取戳（服务端快照瞬时：v1 服务端不承载 rev/updated_at → 以拉取时刻归一，G12）。
    pub fn pulled_at(now: chrono::DateTime<Utc>) -> Self {
        LwwStamp {
            server_rev: 0,
            updated_at: review::iso_utc(now),
            client_id: None,
        }
    }

    /// 本地镜像行戳（server_rev 对账预留列 + updated_at 本地刷新时刻）。
    pub fn local(server_rev: i64, updated_at: &str) -> Self {
        LwwStamp {
            server_rev,
            updated_at: updated_at.to_string(),
            client_id: None,
        }
    }
}

/// LWW 比较（纯函数；三项依次裁决胜，规则可复现）：
/// 1. `server_rev` 大者新（版本序优先于时钟）；
/// 2. 同 rev → `updated_at` 字典序大者新（ISO8601 串可比序）；
/// 3. 同 rev 同 updated_at（**时间戳同源**）→ `client_id` 字典序大者新（None 视作最小）；
/// 4. 全同 → `Equal`（调用方按 KeepLocal 收敛，确定性不变）。
pub fn compare_lww(incoming: &LwwStamp, existing: &LwwStamp) -> Ordering {
    match incoming.server_rev.cmp(&existing.server_rev) {
        Ordering::Equal => match incoming.updated_at.cmp(&existing.updated_at) {
            Ordering::Equal => {
                tie_break(incoming.client_id.as_deref(), existing.client_id.as_deref())
            }
            other => other,
        },
        other => other,
    }
}

/// tie-break（纯函数：None < Some；Some 之间字典序；对称性保证反序调用得同值）。
fn tie_break(incoming: Option<&str>, existing: Option<&str>) -> Ordering {
    match (incoming, existing) {
        (None, None) => Ordering::Equal,
        (None, Some(_)) => Ordering::Less,
        (Some(_), None) => Ordering::Greater,
        (Some(a), Some(b)) => a.cmp(b),
    }
}

/// 合并决策（纯函数：Greater 才覆盖；Equal/Less 一律保留本地=不写无谓行）。
pub fn decide(incoming: &LwwStamp, existing: &LwwStamp) -> MergeChoice {
    match compare_lww(incoming, existing) {
        Ordering::Greater => MergeChoice::ApplyIncoming,
        _ => MergeChoice::KeepLocal,
    }
}

/// 合并取向。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MergeChoice {
    /// 服务端终态覆盖校准（拉取戳更新时）。
    ApplyIncoming,
    /// 本地优先保留（未同步写 / LWW 本地更新）。
    KeepLocal,
}

/// 待保护 card_id 集（未同步本地写 = review_outbox pending 行；拉取不得冲掉）。
pub fn protected_card_ids(pending: &[outbox::ReviewOutboxRow]) -> HashSet<String> {
    pending.iter().map(|row| row.card_id.clone()).collect()
}

/// 合并计划（纯函数输出：应 upsert 的行 + 应本地保留的 id）。
#[derive(Debug, Clone, PartialEq, Default)]
pub struct MergePlan {
    pub apply: Vec<CardRow>,
    pub keep_local: Vec<String>,
}

/// 卡片行 LWW 合并（纯函数）：
/// - 本地无此行 → 入镜像（新行必收）；
/// - 命中**未同步本地写**（outbox pending）→ 本地优先保留，drain 成功后才校准；
/// - 否则按 LWW 裁定：服务端终态（拉取戳）更新才覆盖，本地更新则保留。
pub fn merge_cards(
    incoming: &[CardRow],
    local_ids: &HashSet<String>,
    local_stamps: &HashMap<String, LwwStamp>,
    pull_stamp: &LwwStamp,
    protected: &HashSet<String>,
) -> MergePlan {
    let mut plan = MergePlan::default();
    for row in incoming {
        if !local_ids.contains(&row.id) {
            // 本地无此行 → 入镜像（新行必收）。
            plan.apply.push(row.clone());
            continue;
        }
        if protected.contains(&row.id) {
            plan.keep_local.push(row.id.clone());
            continue;
        }
        match local_stamps.get(&row.id) {
            Some(existing) if decide(pull_stamp, existing) == MergeChoice::ApplyIncoming => {
                plan.apply.push(row.clone());
            }
            Some(_) => plan.keep_local.push(row.id.clone()),
            // 无本地戳（历史行缺 updated_at 不可达）→ 以服务端终态收编。
            None => plan.apply.push(row.clone()),
        }
    }
    plan
}

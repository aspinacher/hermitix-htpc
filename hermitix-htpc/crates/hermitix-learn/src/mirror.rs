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

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

use chrono::Utc;
use hermitix_net::Queue;
use sqlx::SqlitePool;

use crate::cards::{self, CardDto};
use crate::client::{LearnClient, LearnError};
use crate::db::deck::{self, CardRow, DeckRow};
use crate::db::outbox::{self, OutboxEntry};
use crate::decks::{self, DeckDto};
use crate::review;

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

/// 一次镜像同步的结果（供 UI/督导视图展示战果）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SyncOutcome {
    /// review 双写链 drain 战果。
    pub review_pushed: usize,
    pub review_retried: usize,
    pub review_dead_lettered: usize,
    pub diverged: usize,
    /// 卡组/卡片拉取量。
    pub decks_pulled: usize,
    pub cards_pulled: usize,
    /// 落镜像行数 / 本地优先保留行数。
    pub cards_applied: usize,
    pub cards_kept_local: usize,
    /// sync_outbox 通用件待回放条数（v1 停发 push：LEARN-G11 未注册实体名单）。
    pub queued_generic: usize,
    /// 量级退化（≥2000 卡/单 Profile）。
    pub degraded_scale: bool,
}

// ====== sync_outbox 通用件（LRN-19 复用 LOB-27 游标 outbox 模式，不新建同步协议）=====

/// 下一条 client_seq（单调递增；v1 本地堆积回放顺序的凭据）。
pub async fn next_client_seq(pool: &SqlitePool) -> Result<i64, LearnError> {
    let max: Option<i64> =
        sqlx::query_scalar("SELECT COALESCE(MAX(client_seq), 0) FROM sync_outbox")
            .fetch_one(pool)
            .await
            .map_err(crate::decks::db_err)?;
    Ok(max.unwrap_or(0) + 1)
}

/// 登记一条本地写意图（v1 记忆卡族可写实体；同库同事务由调用方组合，P1）。
pub async fn register_local_write(
    pool: &SqlitePool,
    entity_type: &str,
    entity_id: &str,
    op: &str,
    payload: Option<&str>,
    base_cursor: Option<i64>,
) -> Result<i64, LearnError> {
    if lms_write_blocked(entity_type) {
        return Err(LearnError::Validation(format!(
            "LMS 实体只拉不写（T-LEARN-05）: {entity_type}"
        )));
    }
    let seq = next_client_seq(pool).await?;
    outbox::append(pool, entity_type, entity_id, op, payload, seq, base_cursor)
        .await
        .map_err(crate::decks::db_err)
}

/// 通用件待回放清单（v1 停发 push → 只观察不推送，不假承诺「已同步」）。
pub async fn pending_generic_writes(
    pool: &SqlitePool,
    limit: i64,
) -> Result<Vec<OutboxEntry>, LearnError> {
    outbox::list_pending_entries(pool, limit)
        .await
        .map_err(crate::decks::db_err)
}

/// 尚无服务端 push 路由的实体类型（纯函数：去重 + 排序可复现；LEARN-G11 观察面）。
pub fn unsupported_entities(entries: &[OutboxEntry]) -> Vec<String> {
    let mut set: HashSet<&str> = HashSet::new();
    for entry in entries {
        set.insert(entry.entity_type.as_str());
    }
    let mut out: Vec<String> = set.into_iter().map(str::to_string).collect();
    out.sort();
    out
}

// ====== 编排（sync_once：drain outbox → 全量拉 decks → per-deck cards → upsert → LWW merge）=====

/// 本地 deck 戳（server_rev + updated_at 本地刷新时刻；G10 兜底下 LWW 基准）。
async fn local_deck_stamps(
    pool: &SqlitePool,
    user_id: &str,
) -> Result<HashMap<String, LwwStamp>, LearnError> {
    let rows: Vec<(String, i64, String)> =
        sqlx::query_as("SELECT id, server_rev, updated_at FROM deck WHERE user_id = ?")
            .bind(user_id)
            .fetch_all(pool)
            .await
            .map_err(crate::decks::db_err)?;
    Ok(rows
        .into_iter()
        .map(|(id, rev, updated_at)| {
            let stamp = LwwStamp::local(rev, &updated_at);
            (id, stamp)
        })
        .collect())
}

/// 本地 card 戳（同上）。
async fn local_card_stamps(
    pool: &SqlitePool,
    user_id: &str,
) -> Result<HashMap<String, LwwStamp>, LearnError> {
    let rows: Vec<(String, i64, String)> =
        sqlx::query_as("SELECT id, server_rev, updated_at FROM card WHERE user_id = ?")
            .bind(user_id)
            .fetch_all(pool)
            .await
            .map_err(crate::decks::db_err)?;
    Ok(rows
        .into_iter()
        .map(|(id, rev, updated_at)| {
            let stamp = LwwStamp::local(rev, &updated_at);
            (id, stamp)
        })
        .collect())
}

/// 本地镜像 card id 集（合并的「本地是否已有此行」判据）。
async fn local_card_ids(pool: &SqlitePool, user_id: &str) -> Result<HashSet<String>, LearnError> {
    let ids: Vec<String> = sqlx::query_scalar("SELECT id FROM card WHERE user_id = ?")
        .bind(user_id)
        .fetch_all(pool)
        .await
        .map_err(crate::decks::db_err)?;
    Ok(ids.into_iter().collect())
}

/// 本轮应先推后拉的评级行（drain 后仍 pending=未同步本地写，拉取不得冲掉）。
async fn protected_cards(pool: &SqlitePool) -> Result<HashSet<String>, LearnError> {
    let pending = outbox::list_pending(pool, review::DRAIN_BATCH)
        .await
        .map_err(crate::decks::db_err)?;
    Ok(protected_card_ids(&pending))
}

/// 全量拉 decks（服务端按 userId 隔离天然支持，G8；只收本用户，防御性再过滤）。
async fn pull_decks(client: &LearnClient, user_id: &str) -> Result<Vec<DeckDto>, LearnError> {
    let dtos: Vec<DeckDto> = client.get("/api/learn/decks", Queue::Background).await?;
    Ok(dtos.into_iter().filter(|d| d.user_id == user_id).collect())
}

/// per-deck 全量拉 cards（服务端无分页；只收本用户，防御性再过滤）。
async fn pull_deck_cards(
    client: &LearnClient,
    deck_id: &str,
    user_id: &str,
) -> Result<Vec<CardDto>, LearnError> {
    let dtos: Vec<CardDto> = client
        .get(
            &format!("/api/learn/decks/{deck_id}/cards"),
            Queue::Background,
        )
        .await?;
    Ok(dtos.into_iter().filter(|d| d.user_id == user_id).collect())
}

/// sync_once（G8/LRN-19 编排主入口，顺序即契约）：
/// ① drain review 双写链（先推后拉：离线评级先递交给服务端终态）；
/// ② 取待保护集（drain 后仍 pending 的行=未同步本地写）+ 通用件待回放观察；
/// ③ 拉取瞬时戳 → 全量拉 decks → per-deck cards；
/// ④ 读本地 stamp/id 集 → **LWW merge 纯函数**裁定 → upsert 镜像；
/// ⑤ 量级退化提示（≥2000 卡不假承诺 5 分钟收敛）。
///
/// LMS 13 表（T-LEARN-05）零拉取零写入：服务端无端点，v1 只交记忆卡最小闭环。
pub async fn sync_once(
    client: &LearnClient,
    pool: &SqlitePool,
    user_id: &str,
) -> Result<SyncOutcome, LearnError> {
    // ① drain（review 双写链：先推后拉）。
    let drained = review::drain(client, pool, review::MAX_SLEEP_DEFAULT).await?;
    // ② 未同步本地写保护集 + 通用件观察（v1 停发 push，只登记不推送）。
    let protected = protected_cards(pool).await?;
    let generic = pending_generic_writes(pool, GENERIC_SCAN).await?;
    // ③ 拉取戳（服务端快照瞬时；G12 时区归一）。
    let pull_stamp = LwwStamp::pulled_at(Utc::now());
    // ④ decks 全量拉 → LWW 裁定 → upsert。
    let deck_dtos = pull_decks(client, user_id).await?;
    let deck_stamps = local_deck_stamps(pool, user_id).await?;
    let mut decks_apply: Vec<DeckRow> = Vec::with_capacity(deck_dtos.len());
    for dto in &deck_dtos {
        let existing = deck::get_deck(pool, &dto.id)
            .await
            .map_err(crate::decks::db_err)?;
        let row = decks::deck_from_dto(dto, existing.as_ref());
        match deck_stamps.get(&dto.id) {
            Some(existing_stamp)
                if decide(&pull_stamp, existing_stamp) == MergeChoice::KeepLocal =>
            {
                continue;
            }
            _ => decks_apply.push(row),
        }
    }
    if !decks_apply.is_empty() {
        deck::upsert_decks(pool, &decks_apply)
            .await
            .map_err(crate::decks::db_err)?;
    }
    // ⑤ per-deck cards 全量拉 → 合并纯函数 → upsert。
    let mut incoming: Vec<CardRow> = Vec::new();
    for deck_row in deck::list_decks_by_user(pool, user_id)
        .await
        .map_err(crate::decks::db_err)?
    {
        let dtos = pull_deck_cards(client, &deck_row.id, user_id).await?;
        for dto in &dtos {
            let existing = deck::get_card(pool, &dto.id)
                .await
                .map_err(crate::decks::db_err)?;
            incoming.push(cards::card_from_dto(dto, existing.as_ref()));
        }
    }
    let cards_pulled = incoming.len();
    let local_ids = local_card_ids(pool, user_id).await?;
    let card_stamps = local_card_stamps(pool, user_id).await?;
    let plan = merge_cards(&incoming, &local_ids, &card_stamps, &pull_stamp, &protected);
    if !plan.apply.is_empty() {
        deck::upsert_cards(pool, &plan.apply)
            .await
            .map_err(crate::decks::db_err)?;
    }
    Ok(SyncOutcome {
        review_pushed: drained.pushed,
        review_retried: drained.retried,
        review_dead_lettered: drained.dead_lettered,
        diverged: drained.diverged,
        decks_pulled: decks_apply.len(),
        cards_pulled,
        cards_applied: plan.apply.len(),
        cards_kept_local: plan.keep_local.len(),
        queued_generic: generic.len(),
        degraded_scale: pull_scale_hint(cards_pulled).is_some(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::outbox::ReviewEnqueue;
    use crate::db::{connect, run_migrations};
    use hermitix_net::UserInfo;
    use sqlx::SqlitePool;

    async fn pool() -> SqlitePool {
        let p = connect("sqlite::memory:").await.expect("pool");
        run_migrations(&p).await.expect("migrations");
        p
    }

    async fn logged_client(server: &mockito::Server) -> LearnClient {
        let client = LearnClient::connect(server.url().as_str())
            .await
            .expect("client");
        client
            .tokens()
            .apply(
                String::from("at-mirror"),
                Some(String::from("rt-mirror")),
                3600,
                Some(UserInfo {
                    user_id: String::from("u1"),
                    username: String::from("tester"),
                    ..Default::default()
                }),
            )
            .await;
        client
    }

    fn envelope(data: serde_json::Value) -> String {
        serde_json::json!({"code":"ok","message":"","traceId":"t-mirror","data":data}).to_string()
    }

    fn err_envelope(message: &str) -> String {
        format!("{{\"code\":\"INTERNAL_ERROR\",\"message\":\"{message}\"}}")
    }

    fn card_row(id: &str, due_at: &str, ease: i64, interval: i64) -> CardRow {
        CardRow {
            id: id.into(),
            deck_id: String::from("d1"),
            user_id: String::from("u1"),
            front: format!("面-{id}"),
            back: format!("背-{id}"),
            tags_json: None,
            lesson_id: None,
            ease,
            interval_days: interval,
            due_at: due_at.into(),
            lapses: 0,
            last_grade: None,
            last_reviewed_at: None,
            share_code: None,
            server_rev: 0,
            deleted: false,
            deleted_at: None,
        }
    }

    fn card_dto(id: &str, due_at: &str, ease: i64, interval: i64) -> serde_json::Value {
        serde_json::json!({
            "id": id,
            "deckId": "d1",
            "userId": "u1",
            "front": format!("面-{id}"),
            "back": format!("背-{id}"),
            "ease": ease,
            "intervalDays": interval,
            "dueAt": due_at,
            "createdAt": "2026-11-01T09:00:00"
        })
    }

    fn stamp(rev: i64, updated_at: &str) -> LwwStamp {
        LwwStamp::local(rev, updated_at)
    }

    fn stamp_of(id: &str, rev: i64, updated_at: &str) -> (String, LwwStamp) {
        (id.to_string(), stamp(rev, updated_at))
    }

    /// LWW 三级裁决 + tie-break 对称可复现（反序调用得同值）。
    #[test]
    fn lww_compare_rev_then_timestamp_then_tie_break() {
        // ① server_rev 优先于时间戳（rev 大者新，哪怕时间戳更旧）。
        assert_eq!(
            compare_lww(
                &stamp(9, "2020-01-01T00:00:00.000Z"),
                &stamp(2, "2099-01-01T00:00:00.000Z")
            ),
            Ordering::Greater
        );
        assert_eq!(
            compare_lww(
                &stamp(1, "2099-01-01T00:00:00.000Z"),
                &stamp(9, "2020-01-01T00:00:00.000Z")
            ),
            Ordering::Less
        );
        // ② 同 rev → updated_at 大者新（ISO 串字典序）。
        assert_eq!(
            compare_lww(
                &stamp(0, "2026-11-30T00:00:00.000Z"),
                &stamp(0, "2026-11-29T23:59:59.999Z")
            ),
            Ordering::Greater
        );
        // ③ 同 rev 同 updated_at（时间戳同源）→ client_id 字典序大者新；None 视作最小。
        let a = LwwStamp {
            server_rev: 0,
            updated_at: String::from("2026-11-29T10:00:00.000Z"),
            client_id: Some(String::from("client-b")),
        };
        let b = LwwStamp {
            server_rev: 0,
            updated_at: String::from("2026-11-29T10:00:00.000Z"),
            client_id: Some(String::from("client-a")),
        };
        assert_eq!(compare_lww(&a, &b), Ordering::Greater);
        assert_eq!(
            compare_lww(&b, &a),
            Ordering::Less,
            "反序调用得镜像值（可复现）"
        );
        assert_eq!(
            compare_lww(
                &LwwStamp {
                    server_rev: 0,
                    updated_at: String::from("2026-11-29T10:00:00.000Z"),
                    client_id: None
                },
                &b
            ),
            Ordering::Less,
            "None 视作最小"
        );
        // ④ 全同 → Equal → decide 取 KeepLocal（不写无谓行）。
        let same = stamp(3, "2026-11-29T10:00:00.000Z");
        assert_eq!(compare_lww(&same, &same), Ordering::Equal);
        assert_eq!(decide(&same, &same), MergeChoice::KeepLocal);
        // 拉取戳更新才覆盖；本地更新（updated_at 更晚）则保留。
        let pull = LwwStamp::pulled_at(
            chrono::DateTime::parse_from_rfc3339("2026-11-29T12:00:00.000Z")
                .unwrap()
                .with_timezone(&Utc),
        );
        assert_eq!(
            decide(&pull, &stamp(0, "2026-11-29T10:00:00.000Z")),
            MergeChoice::ApplyIncoming
        );
        assert_eq!(
            decide(&pull, &stamp(0, "2026-11-29T13:00:00.000Z")),
            MergeChoice::KeepLocal
        );
    }

    /// pending 本地写不被拉取冲掉；LWW 裁定按 stamp 分工（新行必收/本地更新保留）。
    #[test]
    fn merge_cards_protects_pending_and_honours_lww() {
        let local_ids: HashSet<String> = ["k1", "k2", "k3", "k4"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let local_stamps: HashMap<String, LwwStamp> = [
            stamp_of("k1", 0, "2026-11-29T10:00:00.000Z"), // 旧于拉取 → 覆盖
            stamp_of("k2", 0, "2026-11-29T23:00:00.000Z"), // 新于拉取 → 保留
            stamp_of("k3", 0, "2026-11-29T10:00:00.000Z"),
            stamp_of("k4", 7, "2026-01-01T00:00:00.000Z"), // rev 更高 → 保留
        ]
        .into_iter()
        .collect();
        let protected: HashSet<String> = ["k3".to_string()].into_iter().collect();
        let pull = LwwStamp::pulled_at(
            chrono::DateTime::parse_from_rfc3339("2026-11-29T12:00:00.000Z")
                .unwrap()
                .with_timezone(&Utc),
        );
        let incoming = vec![
            card_row("k1", "2026-11-30T00:00:00.000Z", 260, 3), // 旧本地 → 服务端终态覆盖
            card_row("k2", "2026-12-05T00:00:00.000Z", 300, 9), // 本地更新 → 保留
            card_row("k3", "2026-12-01T00:00:00.000Z", 280, 5), // pending 保护 → 保留
            card_row("k4", "2026-12-02T00:00:00.000Z", 240, 2), // rev 高 → 保留
            card_row("k9", "2026-12-03T00:00:00.000Z", 250, 1), // 新行必收
        ];
        let plan = merge_cards(&incoming, &local_ids, &local_stamps, &pull, &protected);
        let applied: Vec<&str> = plan.apply.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(applied, vec!["k1", "k9"], "覆盖旧本地 + 收编新行");
        let kept: Vec<&str> = plan.keep_local.iter().map(|s| s.as_str()).collect();
        assert_eq!(
            kept,
            vec!["k2", "k3", "k4"],
            "本地更新/pending/高 rev 均保留"
        );
        // 空输入 → 空计划（不炸）。
        let empty = merge_cards(&[], &local_ids, &local_stamps, &pull, &protected);
        assert!(empty.apply.is_empty() && empty.keep_local.is_empty());
        // protected_card_ids 从 pending 行派生。
        let rows = vec![outbox::ReviewOutboxRow {
            id: 1,
            card_id: String::from("k3"),
            grade: 2,
            client_computed_ease: 250,
            client_computed_interval_days: 1,
            client_computed_due_at: String::from("2026-11-30T00:00:00.000Z"),
            graded_at: String::from("2026-11-29T10:00:00.000Z"),
            batch_id: String::from("b1"),
            pushed: 0,
            attempts: 1,
            last_error: None,
        }];
        assert_eq!(protected_card_ids(&rows), HashSet::from(["k3".to_string()]));
    }

    /// 量级退化提示：<2000 承诺区间；≥2000 出提示不假承诺。
    #[test]
    fn pull_scale_hint_boundary() {
        assert_eq!(pull_scale_hint(0), None);
        assert_eq!(pull_scale_hint(1_999), None);
        let hint = pull_scale_hint(MIRROR_CARD_CAP).expect("2000 应提示");
        assert!(hint.contains("2000"), "{hint}");
        assert!(pull_scale_hint(5_000).is_some());
    }

    /// LMS 13 表只拉不写：v1 拉取计划全 Disabled + 写入口被运行期拒绝。
    #[test]
    fn lms_tables_read_only_v1() {
        assert_eq!(LMS_PULL_ENTITIES.len(), 13);
        for entity in LMS_PULL_ENTITIES {
            assert!(is_lms_entity(entity), "{entity} 应属 LMS 族");
            assert_eq!(lms_pull_plan(entity), LmsPullPlan::Disabled);
            assert!(lms_write_blocked(entity), "{entity} 只拉不写");
        }
        // 非 LMS 实体（v1 可写记忆卡族）不属 LMS 族。
        for entity in V1_WRITABLE_ENTITIES {
            assert!(!is_lms_entity(entity), "{entity} 非 LMS");
        }
        assert!(!is_lms_entity("deck"));
        assert!(!is_lms_entity(""));
    }

    /// 编排分层：纯函数（LWW/merge/scale）零 IO 可独立测；编排（sync_once）串起 drain→拉→合。
    #[tokio::test]
    async fn orchestration_layers_pure_and_async() {
        let mut server = mockito::Server::new_async().await;
        // 评级上报 500（drain 失败 → k1 进保护集，本地排期保留）。
        let push_fail = server
            .mock("POST", "/api/learn/review/k1")
            .with_status(500)
            .with_header("content-type", "application/json")
            .with_body(err_envelope("mock down"))
            .expect(1)
            .create_async()
            .await;
        // decks 全量 + per-deck cards 全量。
        let decks_mock = server
            .mock("GET", "/api/learn/decks")
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(envelope(serde_json::json!([
                {"id":"d1","userId":"u1","name":"卡组一","createdAt":"2026-11-01T09:00:00"}
            ])))
            .expect(3)
            .create_async()
            .await;
        let cards_mock = server
            .mock("GET", "/api/learn/decks/d1/cards")
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(envelope(serde_json::json!([
                card_dto("k1", "2026-12-01T00:00:00", 280, 5),
                card_dto("k2", "2026-12-02T00:00:00", 260, 3)
            ])))
            .expect(3)
            .create_async()
            .await;
        let client = logged_client(&server).await;
        let p = pool().await;
        // 本地已评级未推送（k1 进 review_outbox pending）+ 本地镜像 k1/k2。
        sqlx::query(
            "INSERT INTO card(id, deck_id, user_id, front, back, ease, interval_days, due_at, \
             server_rev, deleted) VALUES('k1','d1','u1','面','背',250,0,\
             '2026-11-20T00:00:00.000Z',0,0)",
        )
        .execute(&p)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO card(id, deck_id, user_id, front, back, ease, interval_days, due_at, \
             server_rev, deleted) VALUES('k2','d1','u1','面2','背2',250,1,\
             '2026-11-25T00:00:00.000Z',0,0)",
        )
        .execute(&p)
        .await
        .unwrap();
        outbox::enqueue(
            &p,
            &ReviewEnqueue {
                card_id: String::from("k1"),
                grade: 2,
                client_computed_ease: 250,
                client_computed_interval_days: 1,
                client_computed_due_at: String::from("2026-11-30T00:00:00.000Z"),
                graded_at: String::from("2026-11-29T10:00:00.000Z"),
                batch_id: String::from("b-mirror"),
            },
        )
        .await
        .unwrap();
        // 本地 deck 行（让 per-deck 拉取有路可走）。
        sqlx::query("INSERT INTO deck(id,user_id,name) VALUES('d1','u1','卡组一')")
            .execute(&p)
            .await
            .unwrap();
        // ① 第一次同步：drain 失败 → k1 保护（本地排期不被服务端终态冲掉）。
        let first = sync_once(&client, &p, "u1").await.expect("sync_once #1");
        assert_eq!(first.review_pushed, 0, "drain 失败（500）");
        assert_eq!(first.review_retried, 1);
        assert_eq!(first.cards_kept_local, 1, "k1 未同步本地写被保留");
        assert_eq!(first.cards_applied, 1, "k2 服务端终态覆盖校准");
        assert_eq!(first.decks_pulled, 1);
        let k1 = deck::get_card(&p, "k1").await.unwrap().expect("k1");
        assert_eq!(
            (k1.ease, k1.interval_days, k1.due_at.as_str()),
            (250, 0, "2026-11-20T00:00:00.000Z"),
            "pending 未推 → 本地排期原样保留"
        );
        let k2 = deck::get_card(&p, "k2").await.unwrap().expect("k2");
        assert_eq!((k2.ease, k2.interval_days), (260, 3), "服务端终态校准");

        // ② 第二次同步（服务端恢复推送）：drain 成功 → 保护解除 → k1 被终态覆盖。
        let push_ok = server
            .mock("POST", "/api/learn/review/k1")
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(envelope(serde_json::json!({
                "cardId":"k1","grade":2,"ease":280,"intervalDays":5,
                "dueAt":"2026-12-01T00:00:00"
            })))
            .expect(1)
            .create_async()
            .await;
        let second = sync_once(&client, &p, "u1").await.expect("sync_once #2");
        assert_eq!(second.review_pushed, 1);
        assert_eq!(
            second.diverged, 1,
            "服务端 recompute(280,5) vs 本地计算(250,1) 计入对账"
        );
        assert_eq!(second.cards_kept_local, 0, "保护解除");
        assert_eq!(second.cards_applied, 2, "k1/k2 均以终态校准");
        let k1_after = deck::get_card(&p, "k1").await.unwrap().expect("k1 after");
        assert_eq!(
            (
                k1_after.ease,
                k1_after.interval_days,
                k1_after.due_at.as_str()
            ),
            (280, 5, "2026-12-01T00:00:00"),
            "drain 成功后以服务端终态覆盖校准（v1.1）"
        );
        // 幂等：第三次同步状态不变（同输入同输出，无写膨胀）。
        // 时序确定性（LWW 毫秒戳）：第二次 sync 的 upsert 写 updated_at=DB now
        // （毫秒），第三次 sync 的 pull_stamp 亦取 now；本地 mock+内存 DB 下两次
        // sync 间隔可短于 1ms → 同毫秒 → LWW Equal → 全部 KeepLocal（flaky：
        // cards_applied 偶发 0）。此处跨毫秒再同步，使 pull_stamp 严格晚于本地
        // 刷新戳（产品真实场景同步间隔远大于 1ms，本 sleep 仅为测试确定性）。
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        let third = sync_once(&client, &p, "u1").await.expect("sync_once #3");
        assert_eq!(third.cards_applied, 2);
        assert_eq!(
            deck::list_cards_by_deck(&p, "u1", "d1")
                .await
                .unwrap()
                .len(),
            2,
            "镜像行数稳定（重复同步不膨胀）"
        );
        assert!(!third.degraded_scale);
        assert_eq!(third.queued_generic, 0);
        push_fail.assert_async().await;
        push_ok.assert_async().await;
        decks_mock.assert_async().await;
        cards_mock.assert_async().await;
    }

    /// LMS 表零写：同步全程不落 LMS 13 表（T-LEARN-05 运行期佐证）。
    #[tokio::test]
    async fn sync_once_writes_no_lms_tables() {
        let mut server = mockito::Server::new_async().await;
        server
            .mock("GET", "/api/learn/decks")
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(envelope(serde_json::json!([])))
            .expect(1)
            .create_async()
            .await;
        let client = logged_client(&server).await;
        let p = pool().await;
        let outcome = sync_once(&client, &p, "u1").await.expect("sync");
        assert_eq!(outcome.decks_pulled, 0);
        assert_eq!(outcome.cards_pulled, 0);
        for table in LMS_PULL_ENTITIES {
            let count: i64 = sqlx::query_scalar(&format!("SELECT COUNT(*) FROM {table}"))
                .fetch_one(&p)
                .await
                .unwrap_or_else(|e| panic!("LMS 表 {table} 应存在: {e}"));
            assert_eq!(count, 0, "{table} 应零写（T-LEARN-05）");
        }
        // 写入口对 LMS 实体直接拒（运行期断言）。
        let err = register_local_write(&p, "course", "c1", "upsert", None, None)
            .await
            .expect_err("LMS 写应拒");
        assert!(
            matches!(err, LearnError::Validation(ref m) if m.contains("只拉不写")),
            "{err:?}"
        );
        assert_eq!(pending_generic_writes(&p, 10).await.unwrap().len(), 0);
    }

    /// 通用件登记（LOB-27 游标 outbox 复用）：client_seq 单调 + v1 停发 push 只堆积观察。
    #[tokio::test]
    async fn generic_outbox_registers_with_monotonic_seq_and_stays_pending() {
        let p = pool().await;
        let first = register_local_write(&p, "deck", "d1", "upsert", Some("{}"), Some(0))
            .await
            .expect("register 1");
        let second = register_local_write(&p, "card", "c1", "delete", None, Some(0))
            .await
            .expect("register 2");
        assert!(second > first, "client_seq 单调递增");
        let pending = pending_generic_writes(&p, GENERIC_SCAN)
            .await
            .expect("pending");
        assert_eq!(pending.len(), 2);
        assert_eq!(pending[0].client_seq + 1, pending[1].client_seq);
        let kinds = unsupported_entities(&pending);
        assert_eq!(
            kinds,
            vec!["card".to_string(), "deck".to_string()],
            "去重排序可复现"
        );
        assert!(unsupported_entities(&[]).is_empty());
        // v1：不推送（LEARN-G11 未注册实体名单）→ sync_once 只观察计数。
        let mut server = mockito::Server::new_async().await;
        server
            .mock("GET", "/api/learn/decks")
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(envelope(serde_json::json!([])))
            .expect(1)
            .create_async()
            .await;
        let client = logged_client(&server).await;
        let outcome = sync_once(&client, &p, "u1").await.expect("sync");
        assert_eq!(outcome.queued_generic, 2, "通用件待回放条数如实上报");
        assert_eq!(
            pending_generic_writes(&p, GENERIC_SCAN)
                .await
                .unwrap()
                .len(),
            2,
            "v1 停发 push：不假承诺已同步"
        );
    }
}

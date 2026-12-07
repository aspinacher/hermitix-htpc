// learn mirror sync (rule-22 split)
#[allow(unused_imports)]
use super::lms::*;
#[allow(unused_imports)]
use super::lww::*;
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

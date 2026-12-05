//! review（M5-c，LRN-13/14）：复习调度与会话业务层（到期队列/翻卡会话/自评上报/outbox drain）。
//!
//! 契约锚（docs/需求文档/领域细分/学习领域/契约盘点.md）：
//! - GET /api/learn/review（到期队列；**D-LEARN-01 limit 硬编码 50 无游标**、
//!   **D-LEARN-02 无卡组维度**）→ 本地 list_due/list_due_in_deck 按 due_at 全量排序为主，
//!   服务端 50 条视为「同步兜底批量」（G4 处置）。
//! - POST /api/learn/review/{cardId}（自评上报，body {grade}）。
//! - 到期判定 dueAt<=now **本地时钟权威**；堆积保护**单会话上限 100**（SC-L09 验收）。
//!
//! SM-2 权威位（v1.1 终签）：评级后 (ease, interval_days, due_at) 由 sm2 模块本地计算
//! **即时生效**（离线缓存排期）；learn.db 缓存镜像非权威；重连服务端 recompute 终态校准。
//! 上报链路（D-LEARN-04 服务端无 batch_id 幂等）：**双写**——review_log append-only
//! （对账唯一真相）+ review_outbox enqueue（同事务，P1）；drain 时 POST 逐条上报，
//! 成功 mark_pushed、失败 mark_attempt 退避（tokio::time，Retry-After 优先）、
//! 8 次死信 dead_letter。session batch_id = 客户端生成（review_log.batch_id 留痕，
//! 断点续复 = 重进同队列按 batch_id 排除已评卡，不重复出示）。
//! 验收（LRN-13/14）：4×3 金样一致；三操作翻→评→下一张；中断续复不重复；
//! 堆积保护单会话 ≤100；已评卡正确率计时误差 <5%。

use std::collections::HashSet;
use std::time::Duration;

use chrono::{DateTime, Utc};
use hermitix_net::Queue;
use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;

use crate::cards::CardDto;
use crate::client::{LearnClient, LearnError};
use crate::db::deck::{self, CardBrief, CardRow};
use crate::db::outbox;
use crate::db::review as review_log_db;
use crate::db::review::ReviewLogRow;
use crate::decks::db_err;
use crate::sm2;

/// D-LEARN-01：服务端 GET /api/learn/review 的 limit **硬编码 50**、无客户端可控游标
/// （盘点 §4 实证：handler `int limit = 50`）→ 服务端响应只作「同步兜底批量」。
pub const SERVER_DUE_LIMIT: usize = 50;

/// 本地到期队列捞取上限（list_due/list_due_in_deck 的 LIMIT；再交 SESSION_CAP 截断）。
/// D-LEARN-01/02：本地按 due_at 全量排序为主，捞取量仅防一次读爆内存。
pub const LOCAL_DUE_SCAN: i64 = 5_000;

/// SC-L09 堆积保护：**单会话出示上限 100**（到期堆积时只出示最紧急的 100 张，
/// 其余留待下个会话；超出不假承诺「一次清完」）。
pub const SESSION_CAP: usize = 100;

/// §5.2 重试预算：attempts 达 8 次后进死信（pushed=-1，conflict_center 待人工）。
pub const OUTBOX_MAX_ATTEMPTS: i64 = 8;

/// drain 单批取件上限（list_pending 的 LIMIT；一批内每条至多尝试一次）。
pub const DRAIN_BATCH: i64 = 100;

/// 指数退避基数（毫秒）与单次上限（Retry-After 缺失时的兜底节奏）。
pub const BACKOFF_BASE_MS: u64 = 500;
pub const BACKOFF_CAP_MS: u64 = 60_000;

/// 一次会话内回退睡眠的硬上限（调用方传入 `max_sleep` 钳制；UI 线程友好 + 单测可压缩）。
pub const MAX_SLEEP_DEFAULT: Duration = Duration::from_millis(1_000);

/// 客户端 UUIDv4（依赖无关实现：learn 域 Cargo.toml 未列入 `uuid` crate，
/// R2 白名单纪律下**不自行加依赖** → 以 std `RandomState`（OS 熵密钥）+ 单调序号
/// 派生 122 随机位，按 RFC 4122 version-4 / variant-0b10 布局格式化）。
///
/// 用途仅**本地幂等键**（review_outbox.batch_id / review_log.id），可复现性无要求；
/// 若后续域内引入 uuid crate，本函数可整体替换为零改调用点。
pub fn new_client_uuid_v4() -> String {
    use std::hash::{BuildHasher, Hasher, RandomState};
    use std::sync::atomic::{AtomicU64, Ordering};

    static SEQ: AtomicU64 = AtomicU64::new(0);
    let seq = SEQ.fetch_add(1, Ordering::Relaxed);
    // 两次独立 SipHash 输出（RandomState 每实例 OS 随机密钥）各 64 位 = 128 位熵源。
    let entropy = |salt: u64| -> u64 {
        let state = RandomState::new();
        let mut hasher = state.build_hasher();
        hasher.write_u64(salt ^ seq);
        hasher.write_u64(seq.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        hasher.finish()
    };
    let hi = entropy(0x9E37_79B9_7F4A_7C15) as u128;
    let lo = entropy(0x0123_4567_89AB_CDEF) as u128;
    let mut bits = (hi << 64) | lo;
    // version 4：第 12 个十六进制位（bit 76..79）= 0100。
    bits &= !(0xF_u128 << 76);
    bits |= 4_u128 << 76;
    // variant：bit 62..63 = 0b10。
    bits &= !(0x3_u128 << 62);
    bits |= 0x2_u128 << 62;
    let hex = format!("{bits:032x}");
    format!(
        "{}-{}-{}-{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32]
    )
}

/// ISO8601 归一（DB TXT_NOW `%Y-%m-%dT%H:%M:%fZ` 同格式：毫秒 + Z 后缀，字符串可比序）。
pub fn iso_utc(ts: DateTime<Utc>) -> String {
    ts.to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

/// GET /api/learn/review 响应（盘点 §3：`{items:Card[],count}`，limit 50 硬编码、
/// 无 deck_id 维度）——`items` 与 cards 的 Card DTO 同构（Card.java 八列平铺）。
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DueQueueDto {
    pub items: Vec<CardDto>,
    #[serde(default)]
    pub count: Option<i64>,
}

/// POST /api/learn/review/{cardId} 响应（Sm2.java 服务端 recompute 终态：
/// `{cardId,grade,ease,intervalDays,dueAt}`；盘点 §3 记「camelCase + snake 混排」，
/// 故每列附 snake_case alias 容缺，双命名映射不炸）。
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GradeAckDto {
    #[serde(alias = "card_id")]
    pub card_id: String,
    #[serde(default)]
    pub grade: i64,
    #[serde(default)]
    pub ease: i64,
    #[serde(alias = "interval_days")]
    pub interval_days: i64,
    #[serde(default)]
    pub due_at: String,
}

/// POST /api/learn/review/{cardId} 请求体（盘点 §3：body 仅 `{grade}`）。
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct GradeBody {
    pub grade: i64,
}

/// 评级即时生效结果（本地 SM-2 计算 + 双写落证；供 UI 展示与对账）。
#[derive(Debug, Clone, PartialEq)]
pub struct GradeOutcome {
    pub card_id: String,
    pub grade: i64,
    /// 本地 SM-2 计算值（离线缓存排期；服务端 recompute 终态为重连后校准输入）。
    pub ease: i64,
    pub interval_days: i64,
    pub due_at: DateTime<Utc>,
    pub due_at_text: String,
    /// review_log 行 id（对账唯一真相的落点）。
    pub log_id: String,
    pub batch_id: String,
    /// 评级后队列剩余张数（未 advance 前的口径）。
    pub remaining: usize,
}

/// 单卡会话出示项（队列投影 + 翻卡取全文；纯本地，零网络）。
#[derive(Debug, Clone, PartialEq)]
pub struct SessionCard {
    pub card: CardRow,
}

/// 复习会话队列（到期堆积本地截断 + 断点续复 + 单会话上限）。
///
/// 生命周期：`open`/`resume` → 反复「翻 current/flip → 评 grade → 下一张 advance」→
/// `remaining()==0` 结束。评级只动当前卡；`advance` 才前移指针（三步显式分离，
/// 评后不翻页不会重复出示同一张——`graded_ids` 兜底）。
#[derive(Debug, Clone)]
pub struct SessionQueue {
    user_id: String,
    batch_id: String,
    deck_id: Option<String>,
    queue: Vec<CardBrief>,
    pos: usize,
    graded_ids: HashSet<String>,
}

/// 队列截断（纯函数：到期全量排序后的堆积保护上限；单测直接喂超长序列）。
pub fn cap_session(cards: Vec<CardBrief>) -> Vec<CardBrief> {
    cards.into_iter().take(SESSION_CAP).collect()
}

/// grade 域前置校验（服务端 400 `grade 须为 0~3` 本地先行收敛，省一次必败往返）。
pub fn validate_grade(grade: i64) -> Result<(), LearnError> {
    if (sm2::GRADE_MIN..=sm2::GRADE_MAX).contains(&grade) {
        Ok(())
    } else {
        Err(LearnError::Validation(format!("grade 须为 0~3: {grade}")))
    }
}

impl SessionQueue {
    /// 开新会话（batch_id = 客户端 UUIDv4，整批同值；review_log/review_outbox 双写留痕）。
    pub async fn open(
        pool: &SqlitePool,
        user_id: &str,
        deck_id: Option<&str>,
    ) -> Result<Self, LearnError> {
        let due = load_due(pool, user_id, deck_id).await?;
        Ok(SessionQueue {
            user_id: user_id.to_string(),
            batch_id: new_client_uuid_v4(),
            deck_id: deck_id.map(str::to_string),
            queue: cap_session(due),
            pos: 0,
            graded_ids: HashSet::new(),
        })
    }

    /// 断点续复：重进同队列，按 `batch_id` 排除本批已评卡（不重复出示）；
    /// 复用原 batch_id（同批重发同值，服务端/本地双键去重，D-LEARN-04）。
    pub async fn resume(
        pool: &SqlitePool,
        user_id: &str,
        deck_id: Option<&str>,
        batch_id: &str,
    ) -> Result<Self, LearnError> {
        let due = load_due(pool, user_id, deck_id).await?;
        let graded_in_batch: HashSet<String> = review_log_db::list_by_batch(pool, batch_id)
            .await
            .map_err(db_err)?
            .into_iter()
            .map(|row| row.card_id)
            .collect();
        let queue: Vec<CardBrief> = due
            .into_iter()
            .filter(|card| !graded_in_batch.contains(&card.id))
            .collect();
        Ok(SessionQueue {
            user_id: user_id.to_string(),
            batch_id: batch_id.to_string(),
            deck_id: deck_id.map(str::to_string),
            queue: cap_session(queue),
            pos: 0,
            graded_ids: graded_in_batch,
        })
    }

    /// 当前出示卡（None=会话结束）。
    pub fn current(&self) -> Option<&CardBrief> {
        self.queue.get(self.pos)
    }

    /// 翻卡（取当前卡全文 = 一次镜像读，零网络；会话只持有队列投影）。
    pub async fn flip(&self, pool: &SqlitePool) -> Result<Option<CardRow>, LearnError> {
        let Some(brief) = self.current() else {
            return Ok(None);
        };
        deck::get_card(pool, &brief.id).await.map_err(db_err)
    }

    /// 评级（三步之二）：本地 SM-2 计算 → 同事务双写（review_log append-only +
    /// review_outbox enqueue）→ card 调度态即时生效。**不前移指针**（下一步 advance）。
    ///
    /// 事务边界（P1 同库同事务）：任一写入失败整体回滚——log 与 outbox 同生同灭，
    /// 不落「有对账无上报」或「有上报无对账」的半边状态。
    pub async fn grade(
        &mut self,
        pool: &SqlitePool,
        grade: i64,
        elapsed_ms: Option<i64>,
        now: DateTime<Utc>,
    ) -> Result<GradeOutcome, LearnError> {
        validate_grade(grade)?;
        let Some(brief) = self.current().cloned() else {
            return Err(LearnError::Validation(String::from("会话已结束，无待评卡")));
        };
        if self.graded_ids.contains(&brief.id) {
            return Err(LearnError::Validation(String::from(
                "该卡本批已评级，请先翻到下一张",
            )));
        }
        let row = deck::get_card(pool, &brief.id)
            .await
            .map_err(db_err)?
            .ok_or_else(|| {
                LearnError::NotFound(format!("卡片本地不存在，请先刷新卡片列表: {}", brief.id))
            })?;
        // 权威位（v1.1）：评级后 (ease, interval_days, due_at) 由 sm2 模块本地计算，
        // 即时写入本地缓存排期（UI 零等待）；服务端 recompute 终态为重连后校准输入。
        let schedule = sm2::next(row.ease, row.interval_days, grade, now)
            .map_err(|e| LearnError::Validation(e.to_string()))?;
        let due_at_text = iso_utc(schedule.due_at);
        let reviewed_at = iso_utc(now);
        let log_id = new_client_uuid_v4();
        let log_row = ReviewLogRow {
            id: log_id.clone(),
            card_id: row.id.clone(),
            user_id: self.user_id.clone(),
            grade,
            elapsed_ms,
            prev_ease: Some(row.ease),
            prev_interval_days: Some(row.interval_days),
            next_ease: Some(schedule.ease),
            next_interval_days: Some(schedule.interval_days),
            due_at: Some(due_at_text.clone()),
            reviewed_at: reviewed_at.clone(),
            source: String::from("client"),
            batch_id: Some(self.batch_id.clone()),
        };
        let enqueue = outbox::ReviewEnqueue {
            card_id: row.id.clone(),
            grade,
            client_computed_ease: schedule.ease,
            client_computed_interval_days: schedule.interval_days,
            client_computed_due_at: due_at_text.clone(),
            graded_at: reviewed_at.clone(),
            batch_id: self.batch_id.clone(),
        };
        let mut updated = row.clone();
        updated.ease = schedule.ease;
        updated.interval_days = schedule.interval_days;
        updated.due_at = due_at_text.clone();
        updated.last_grade = Some(grade);
        updated.last_reviewed_at = Some(reviewed_at);
        // lapses：grade 0（忘记）+1；服务端不承载该列 → 纯本地统计列（LEARN-G19 快照可对账）。
        if grade == 0 {
            updated.lapses = row.lapses + 1;
        }
        let mut tx = pool.begin().await.map_err(db_err)?;
        // 顺序=对账真相先行（append-only）→ 上报意图 → 本地排期；
        // 任一步 Err 即整体回滚（半边状态不可见）。
        review_log_db::append(&mut *tx, &log_row)
            .await
            .map_err(db_err)?;
        outbox::enqueue(&mut *tx, &enqueue).await.map_err(db_err)?;
        deck::upsert_cards(&mut *tx, std::slice::from_ref(&updated))
            .await
            .map_err(db_err)?;
        tx.commit().await.map_err(db_err)?;
        self.graded_ids.insert(brief.id.clone());
        Ok(GradeOutcome {
            card_id: brief.id,
            grade,
            ease: schedule.ease,
            interval_days: schedule.interval_days,
            due_at: schedule.due_at,
            due_at_text,
            log_id,
            batch_id: self.batch_id.clone(),
            remaining: self.queue.len() - self.pos,
        })
    }

    /// 下一张（三步之三：前移指针并返回新当前卡；None=会话结束）。
    pub fn advance(&mut self) -> Option<&CardBrief> {
        if self.pos < self.queue.len() {
            self.pos += 1;
        }
        self.current()
    }

    /// 本批已评张数。
    pub fn graded_count(&self) -> usize {
        self.graded_ids.len()
    }

    /// 剩余待评张数。
    pub fn remaining(&self) -> usize {
        self.queue.len().saturating_sub(self.pos)
    }

    /// 剩余待评卡 id 序列（UI 预取/断点续复对账用；顺序=出示顺序）。
    pub fn remaining_ids(&self) -> Vec<&str> {
        self.queue[self.pos..]
            .iter()
            .map(|c| c.id.as_str())
            .collect()
    }

    /// 批次幂等键（review_log/review_outbox 双写留痕；断点续复凭此排除已评卡）。
    pub fn batch_id(&self) -> &str {
        &self.batch_id
    }

    /// 会话用户（单 Profile 口径，COM-06 隔离）。
    pub fn user_id(&self) -> &str {
        &self.user_id
    }

    /// 会话卡组维度（None=全量到期卡；服务端无 deck_id 过滤，本地先行，D-LEARN-02）。
    pub fn deck_id(&self) -> Option<&str> {
        self.deck_id.as_deref()
    }
}

/// 到期队列本地捞取（D-LEARN-01/02 兜底主路径：due_at<=now 全量按 due_at 升序，
/// 已排 tombstone；卡组维度本地过滤）。
async fn load_due(
    pool: &SqlitePool,
    user_id: &str,
    deck_id: Option<&str>,
) -> Result<Vec<CardBrief>, LearnError> {
    let rows = match deck_id {
        Some(deck_id) => deck::list_due_in_deck(pool, user_id, deck_id, LOCAL_DUE_SCAN).await,
        None => deck::list_due(pool, user_id, LOCAL_DUE_SCAN).await,
    }
    .map_err(db_err)?;
    Ok(rows)
}

/// 服务端到期批量（同步兜底：GET /api/learn/review，limit 50 硬编码无游标 →
/// 只作重连后的批量校准输入，不作会话主队列；本地 list_due 才是出示口径）。
pub async fn server_due_batch(client: &LearnClient) -> Result<Vec<CardDto>, LearnError> {
    let queue: DueQueueDto = client.get("/api/learn/review", Queue::Background).await?;
    Ok(queue.items.into_iter().take(SERVER_DUE_LIMIT).collect())
}

/// 单条上报（POST /api/learn/review/{cardId}，body {grade}；服务端 recompute 终态回包）。
pub async fn post_grade(
    client: &LearnClient,
    card_id: &str,
    grade: i64,
) -> Result<GradeAckDto, LearnError> {
    client
        .post_json(
            &format!("/api/learn/review/{card_id}"),
            &GradeBody { grade },
            Queue::Background,
        )
        .await
}

/// drain 结果（供上层/督导视图展示一次 flush 的战果）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DrainReport {
    /// 成功上报并 mark_pushed 的条数。
    pub pushed: usize,
    /// 失败条数（attempts+1；含其中已转死信者，死信条数见 `dead_lettered`）。
    pub retried: usize,
    /// attempts 达 8 次进死信的条数（pushed=-1，待人工）。
    pub dead_lettered: usize,
    /// 服务端 recompute 与本地计算不一致的条数（对账输入；>5% 触发 sm2 金样回归）。
    pub diverged: usize,
}

/// 退避时长（纯函数：Retry-After 优先，缺失走 500ms×2^(n-1) 指数、上限 60s）。
/// `attempts` = 本次失败后的累计尝试次数（≥1）。
pub fn backoff_delay(attempts: i64, retry_after_secs: Option<u64>) -> Duration {
    match retry_after_secs {
        Some(secs) => Duration::from_secs(secs),
        None => {
            let shift = (attempts - 1).clamp(0, 7) as u32;
            let ms = BACKOFF_BASE_MS
                .saturating_mul(1u64 << shift)
                .min(BACKOFF_CAP_MS);
            Duration::from_millis(ms)
        }
    }
}

/// review_outbox drain（逐条 POST 上报；成功 mark_pushed、失败 mark_attempt 退避、
/// 8 次死信）。一批内每条至多尝试一次；`max_sleep` 钳制实际睡眠（防 UI 线程久睡）。
///
/// 睡眠用途：失败后按退避节奏放缓后续取件节奏（不给故障中的服务端叠压）；
/// 重试发生在下一次 drain（重进同队列，pending 行按 id 升序天然续漏）。
pub async fn drain(
    client: &LearnClient,
    pool: &SqlitePool,
    max_sleep: Duration,
) -> Result<DrainReport, LearnError> {
    let pending = outbox::list_pending(pool, DRAIN_BATCH)
        .await
        .map_err(db_err)?;
    let mut report = DrainReport::default();
    for entry in &pending {
        let retry_after = match post_grade(client, &entry.card_id, entry.grade).await {
            Ok(ack) => {
                outbox::mark_pushed(pool, entry.id).await.map_err(db_err)?;
                report.pushed += 1;
                // 服务端 recompute 终态 vs 本地计算：口径一致=0 差异（差异计入对账）。
                if ack.ease != entry.client_computed_ease
                    || ack.interval_days != entry.client_computed_interval_days
                {
                    report.diverged += 1;
                }
                continue;
            }
            Err(LearnError::RateLimited { retry_after_secs }) => {
                // 429 同样登记一次尝试（重试预算照扣；否则限流会绕开 8 次死信闸）。
                outbox::mark_attempt(pool, entry.id, "429 请求过于频繁")
                    .await
                    .map_err(db_err)?;
                report.retried += 1;
                retry_after_secs
                    .map(Duration::from_secs)
                    .unwrap_or_else(|| backoff_delay(entry.attempts + 1, None))
            }
            Err(e) => {
                // last_error 供人工排障：空文案（如 Internal("")）兜底为 Debug 形态。
                let detail = {
                    let text = e.to_string();
                    if text.trim().is_empty() {
                        format!("{e:?}")
                    } else {
                        text
                    }
                };
                outbox::mark_attempt(pool, entry.id, &detail)
                    .await
                    .map_err(db_err)?;
                report.retried += 1;
                backoff_delay(entry.attempts + 1, None)
            }
        };
        // 退避睡眠（钳制后）；死信行不再睡眠。
        if entry.attempts + 1 >= OUTBOX_MAX_ATTEMPTS {
            outbox::dead_letter(pool, entry.id).await.map_err(db_err)?;
            report.dead_lettered += 1;
        } else {
            let sleep = retry_after.min(max_sleep);
            if !sleep.is_zero() {
                tokio::time::sleep(sleep).await;
            }
        }
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{connect, run_migrations};
    use chrono::{Duration as CDuration, TimeZone};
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
                String::from("at-test"),
                Some(String::from("rt-test")),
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
        serde_json::json!({"code":"ok","message":"","traceId":"t-review","data":data}).to_string()
    }

    /// 固定 now（单测确定性；ISO 与 DB TXT_NOW 同格式）。
    fn fixed_now() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 11, 29, 10, 0, 0).unwrap()
    }

    fn card(id: &str, deck_id: &str, due_at: &str) -> CardRow {
        CardRow {
            id: id.into(),
            deck_id: deck_id.into(),
            user_id: String::from("u1"),
            front: format!("面-{id}"),
            back: format!("背-{id}"),
            tags_json: None,
            lesson_id: None,
            ease: 250,
            interval_days: 0,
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

    /// 到期卡（due_at<=now）+ 未到期卡不入队。
    async fn seed_due(pool: &SqlitePool, cards: &[CardRow]) {
        // 直接 SQL 落库（绕过业务层写入路径，仅造镜像态）。
        for c in cards {
            let sql = "INSERT INTO card(id, deck_id, user_id, front, back, tags_json, lesson_id, \
                       ease, interval_days, due_at, lapses, last_grade, last_reviewed_at, \
                       share_code, server_rev, deleted, deleted_at) \
                       VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)";
            sqlx::query(sql)
                .bind(&c.id)
                .bind(&c.deck_id)
                .bind(&c.user_id)
                .bind(&c.front)
                .bind(&c.back)
                .bind(c.tags_json.as_deref())
                .bind(c.lesson_id.as_deref())
                .bind(c.ease)
                .bind(c.interval_days)
                .bind(&c.due_at)
                .bind(c.lapses)
                .bind(c.last_grade)
                .bind(c.last_reviewed_at.as_deref())
                .bind(c.share_code.as_deref())
                .bind(c.server_rev)
                .bind(c.deleted)
                .bind(c.deleted_at.as_deref())
                .execute(pool)
                .await
                .expect("seed card");
        }
    }

    /// 到期队列按 due_at 升序 + 未到期/已删不出 + 单会话上限截断到 100。
    #[tokio::test]
    async fn due_queue_orders_by_due_at_and_caps_session() {
        let p = pool().await;
        let mut cards = vec![
            card("k-early", "d1", "2020-01-01T00:00:00.000Z"),
            card("k-mid", "d1", "2020-06-01T00:00:00.000Z"),
            card("k-now", "d1", "2020-12-01T00:00:00.000Z"),
            card("k-late", "d1", "2020-12-31T23:00:00.000Z"),
            // 远未到期不入队。
            card("k-future", "d1", "2099-01-01T00:00:00.000Z"),
            // tombstone 不入队。
            card("k-dead", "d1", "2020-03-01T00:00:00.000Z"),
        ];
        cards
            .iter_mut()
            .find(|c| c.id == "k-dead")
            .expect("k-dead 在种子内")
            .deleted = true;
        seed_due(&p, &cards).await;
        // 另外两张卡组的到期卡（全量口径应收）。
        seed_due(&p, &[card("k-other", "d2", "2020-02-01T00:00:00.000Z")]).await;

        let session = SessionQueue::open(&p, "u1", None).await.expect("open");
        assert_eq!(session.deck_id(), None);
        let ids: Vec<&str> = session.remaining_ids();
        assert_eq!(
            ids,
            vec!["k-early", "k-other", "k-mid", "k-now", "k-late"],
            "due_at 升序；未到期与 tombstone 排除"
        );

        // 卡组维度本地过滤（D-LEARN-02）。
        let scoped = SessionQueue::open(&p, "u1", Some("d2"))
            .await
            .expect("scoped");
        assert_eq!(scoped.remaining_ids(), vec!["k-other"]);
    }

    /// 堆积保护：105 张到期卡 → 单会话只出示 100（cap_session 纯函数同口径）。
    #[tokio::test]
    async fn session_cap_stops_at_100() {
        let p = pool().await;
        let cards: Vec<CardRow> = (0..105)
            .map(|i| {
                card(
                    &format!("k{i:03}"),
                    "d1",
                    &format!("2026-11-{:02}T00:00:00.000Z", i % 28 + 1),
                )
            })
            .collect();
        seed_due(&p, &cards).await;
        let session = SessionQueue::open(&p, "u1", None).await.expect("open");
        assert_eq!(session.remaining(), SESSION_CAP);
        // 纯函数直接喂超长序列（同口径同截断）。
        let briefs = deck::list_due(&p, "u1", LOCAL_DUE_SCAN).await.unwrap();
        assert_eq!(cap_session(briefs.clone()).len(), SESSION_CAP);
        assert_eq!(briefs.len(), 105, "本地全量排序未截断（截断在会话层）");
    }

    /// 翻→评→下一张三操作 + 评级后 card 调度态即时生效（离线缓存排期）。
    #[tokio::test]
    async fn flip_grade_next_three_steps() {
        let p = pool().await;
        seed_due(
            &p,
            &[
                card("k1", "d1", "2026-11-20T00:00:00.000Z"),
                card("k2", "d1", "2026-11-21T00:00:00.000Z"),
            ],
        )
        .await;
        let mut session = SessionQueue::open(&p, "u1", None).await.expect("open");
        assert_eq!(session.current().map(|c| c.id.as_str()), Some("k1"));

        // ① 翻：取当前卡全文（含背面）。
        let flipped = session.flip(&p).await.expect("flip").expect("有卡");
        assert_eq!(flipped.id, "k1");
        assert_eq!(flipped.back, "背-k1");

        // ② 评：SM-2 本地计算 + 双写 + 调度态即时生效。
        let outcome = session
            .grade(&p, 2, Some(4200), fixed_now())
            .await
            .expect("grade");
        assert_eq!(outcome.card_id, "k1");
        // grade 2：interval=round(0? 1 : 0×250/100) → cur=0 → interval=1；ease 不动 250。
        assert_eq!((outcome.ease, outcome.interval_days), (250, 1));
        assert_eq!(outcome.due_at, fixed_now() + CDuration::days(1));
        assert_eq!(outcome.remaining, 2, "未 advance 前剩余 2");
        assert_eq!(session.graded_count(), 1);
        assert_eq!(session.batch_id(), outcome.batch_id);

        let row = deck::get_card(&p, "k1").await.unwrap().expect("row");
        assert_eq!((row.ease, row.interval_days), (250, 1));
        assert_eq!(row.due_at, "2026-11-30T10:00:00.000Z");
        assert_eq!(row.last_grade, Some(2));
        assert_eq!(
            row.last_reviewed_at.as_deref(),
            Some("2026-11-29T10:00:00.000Z")
        );
        assert_eq!(row.lapses, 0);

        // 未 advance 前重复评同一张 → Validation（不重复出示、不双写）。
        let dup = session.grade(&p, 2, None, fixed_now()).await;
        assert!(
            matches!(dup, Err(LearnError::Validation(ref m)) if m.contains("已评级")),
            "{dup:?}"
        );
        assert_eq!(
            review_log_db::list_by_card(&p, "k1").await.unwrap().len(),
            1,
            "未双写"
        );

        // ③ 下一张：指针前移，出示第二张。
        assert_eq!(session.advance().map(|c| c.id.as_str()), Some("k2"));
        let outcome2 = session
            .grade(&p, 0, None, fixed_now())
            .await
            .expect("grade k2");
        assert_eq!(outcome2.card_id, "k2");
        // grade 0：ease=max(130,250-20)=230、interval=1、lapses+1。
        assert_eq!((outcome2.ease, outcome2.interval_days), (230, 1));
        let row2 = deck::get_card(&p, "k2").await.unwrap().expect("row2");
        assert_eq!(row2.lapses, 1);
        assert!(session.advance().is_none(), "会话结束");
        assert_eq!(session.remaining(), 0);
        // 评审结束后的 grade → Validation（无待评卡）。
        let end = session.grade(&p, 3, None, fixed_now()).await;
        assert!(
            matches!(end, Err(LearnError::Validation(ref m)) if m.contains("会话已结束")),
            "{end:?}"
        );
    }

    /// 双写同事务：review_log append-only + review_outbox enqueue + card 排期同生同灭。
    #[tokio::test]
    async fn double_write_log_and_outbox_same_transaction() {
        let p = pool().await;
        seed_due(&p, &[card("k1", "d1", "2026-11-20T00:00:00.000Z")]).await;
        let mut session = SessionQueue::open(&p, "u1", None).await.expect("open");
        let outcome = session
            .grade(&p, 3, Some(900), fixed_now())
            .await
            .expect("grade");
        // 同批：review_log 1 行（对账唯一真相）+ review_outbox 1 行待推。
        let logs = review_log_db::list_by_batch(&p, &outcome.batch_id)
            .await
            .unwrap();
        assert_eq!(logs.len(), 1);
        assert_eq!(logs[0].id, outcome.log_id);
        assert_eq!((logs[0].grade, logs[0].card_id.as_str()), (3, "k1"));
        assert_eq!(logs[0].prev_ease, Some(250));
        assert_eq!(logs[0].next_ease, Some(265), "g3 先行更新 ease");
        assert_eq!(logs[0].source, "client");
        let pending = outbox::list_pending(&p, 10).await.unwrap();
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].batch_id, outcome.batch_id);
        assert_eq!(
            (
                pending[0].client_computed_ease,
                pending[0].client_computed_interval_days
            ),
            (265, 2),
            "outbox 记客户端计算值（服务端终态校准输入）"
        );
        assert_eq!(pending[0].graded_at, "2026-11-29T10:00:00.000Z");
        assert_eq!(quick_check_ok(&p).await, "ok");
    }

    /// 事务原子性：第三步 card upsert 失败（tags_json 非合法 JSON）→ log 与 outbox
    /// 一并回滚（半边状态不可见）。
    #[tokio::test]
    async fn double_write_rolls_back_atomically() {
        let p = pool().await;
        seed_due(&p, &[card("k1", "d1", "2026-11-20T00:00:00.000Z")]).await;
        // 直接 SQL 塞入非法 payload（绕过 upsert 的 JSON 边界校验），使第三步必败。
        sqlx::query("UPDATE card SET tags_json = ? WHERE id = 'k1'")
            .bind("not-json")
            .execute(&p)
            .await
            .unwrap();
        let mut session = SessionQueue::open(&p, "u1", None).await.expect("open");
        let err = session
            .grade(&p, 2, None, fixed_now())
            .await
            .expect_err("第三步应败");
        assert!(
            matches!(err, LearnError::Internal(ref m) if m.contains("learn db")),
            "{err:?}"
        );
        assert!(
            review_log_db::list_by_card(&p, "k1")
                .await
                .unwrap()
                .is_empty(),
            "review_log 不落半边行"
        );
        assert!(
            outbox::list_pending(&p, 10).await.unwrap().is_empty(),
            "review_outbox 不落半边行"
        );
        assert_eq!(session.graded_count(), 0, "会话态不前进");
    }

    /// grade 越界本地前置拒绝（等服务端 400 前先拒；零写入零 HTTP）。
    #[tokio::test]
    async fn grade_validation_rejects_before_writes() {
        let p = pool().await;
        seed_due(&p, &[card("k1", "d1", "2026-11-20T00:00:00.000Z")]).await;
        let mut session = SessionQueue::open(&p, "u1", None).await.expect("open");
        for bad in [4i64, -1] {
            let err = session
                .grade(&p, bad, None, fixed_now())
                .await
                .expect_err("应拒");
            assert!(
                matches!(err, LearnError::Validation(ref m) if m.contains("grade 须为 0~3")),
                "{err:?}"
            );
        }
        assert_eq!(validate_grade(0), Ok(()));
        assert_eq!(validate_grade(3), Ok(()));
        assert!(review_log_db::list_by_card(&p, "k1")
            .await
            .unwrap()
            .is_empty());
        assert!(outbox::list_pending(&p, 10).await.unwrap().is_empty());
    }

    /// drain 成功：逐条 POST → mark_pushed（pushed=1 不再 pending）+ 终态一致 diverged=0。
    #[tokio::test]
    async fn drain_posts_pending_and_marks_pushed() {
        let mut server = mockito::Server::new_async().await;
        let m1 = server
            .mock("POST", "/api/learn/review/k1")
            .with_status(200)
            .with_header("content-type", "application/json")
            .match_body(mockito::Matcher::PartialJson(
                serde_json::json!({"grade": 2}),
            ))
            .with_body(envelope(serde_json::json!({
                "cardId":"k1","grade":2,"ease":250,"intervalDays":1,
                "dueAt":"2026-11-30T10:00:00"
            })))
            .expect(1)
            .create_async()
            .await;
        let m2 = server
            .mock("POST", "/api/learn/review/k2")
            .with_status(200)
            .with_header("content-type", "application/json")
            .match_body(mockito::Matcher::PartialJson(
                serde_json::json!({"grade": 3}),
            ))
            .with_body(envelope(serde_json::json!({
                "cardId":"k2","grade":3,"ease":265,"intervalDays":2,
                "dueAt":"2026-12-01T10:00:00"
            })))
            .expect(1)
            .create_async()
            .await;
        let client = logged_client(&server).await;
        let p = pool().await;
        for (card_id, grade, ease, interval) in [("k1", 2i64, 250i64, 1i64), ("k2", 3, 265, 2)] {
            outbox::enqueue(
                &p,
                &outbox::ReviewEnqueue {
                    card_id: card_id.into(),
                    grade,
                    client_computed_ease: ease,
                    client_computed_interval_days: interval,
                    client_computed_due_at: String::from("2026-11-30T10:00:00.000Z"),
                    graded_at: String::from("2026-11-29T10:00:00.000Z"),
                    batch_id: String::from("b-drain"),
                },
            )
            .await
            .unwrap();
        }
        let report = drain(&client, &p, Duration::ZERO).await.expect("drain");
        assert_eq!(report.pushed, 2);
        assert_eq!(report.diverged, 0);
        assert_eq!(report.retried, 0);
        assert_eq!(report.dead_lettered, 0);
        assert!(
            outbox::list_pending(&p, 10).await.unwrap().is_empty(),
            "无待推"
        );
        assert_eq!(outbox::get(&p, 1).await.unwrap().unwrap().pushed, 1);
        assert_eq!(outbox::get(&p, 2).await.unwrap().unwrap().pushed, 1);
        m1.assert_async().await;
        m2.assert_async().await;
    }

    /// drain 失败：mark_attempt 退避（attempts+1）；服务端终态与本地计算不一致计入 diverged。
    #[tokio::test]
    async fn drain_failure_marks_attempt_and_backs_off() {
        let mut server = mockito::Server::new_async().await;
        let m = server
            .mock("POST", "/api/learn/review/k1")
            .with_status(500)
            .with_header("content-type", "application/json")
            .with_body(String::from(
                "{\"code\":\"INTERNAL_ERROR\",\"message\":\"mock upstream down\"}",
            ))
            .expect(1)
            .create_async()
            .await;
        let diverge = server
            .mock("POST", "/api/learn/review/k2")
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(envelope(serde_json::json!({
                "cardId":"k2","grade":2,"ease":999,"intervalDays":9,
                "dueAt":"2026-12-01T10:00:00"
            })))
            .expect(1)
            .create_async()
            .await;
        let client = logged_client(&server).await;
        let p = pool().await;
        outbox::enqueue(
            &p,
            &outbox::ReviewEnqueue {
                card_id: String::from("k1"),
                grade: 2,
                client_computed_ease: 250,
                client_computed_interval_days: 1,
                client_computed_due_at: String::from("2026-11-30T10:00:00.000Z"),
                graded_at: String::from("2026-11-29T10:00:00.000Z"),
                batch_id: String::from("b-fail"),
            },
        )
        .await
        .unwrap();
        outbox::enqueue(
            &p,
            &outbox::ReviewEnqueue {
                card_id: String::from("k2"),
                grade: 2,
                client_computed_ease: 250,
                client_computed_interval_days: 1,
                client_computed_due_at: String::from("2026-11-30T10:00:00.000Z"),
                graded_at: String::from("2026-11-29T10:00:00.000Z"),
                batch_id: String::from("b-fail"),
            },
        )
        .await
        .unwrap();
        // max_sleep=ZERO → 单测不等真实退避（退避时长由 backoff_delay 纯函数断言）。
        let report = drain(&client, &p, Duration::ZERO).await.expect("drain");
        assert_eq!(report.pushed, 1);
        assert_eq!(report.retried, 1);
        assert_eq!(
            report.diverged, 1,
            "服务端 recompute 与本地计算不一致计入对账"
        );
        let stuck = outbox::get(&p, 1).await.unwrap().unwrap();
        assert_eq!((stuck.pushed, stuck.attempts), (0, 1), "仍在待推、预算 +1");
        assert!(stuck.last_error.as_deref().is_some_and(|m| !m.is_empty()));
        m.assert_async().await;
        diverge.assert_async().await;
    }

    /// 退避时长口径（纯函数）：Retry-After 优先；缺失 500ms×2^(n-1) 指数 + 60s 上限。
    #[tokio::test]
    async fn backoff_delay_retry_after_first_then_exponential() {
        assert_eq!(
            backoff_delay(1, Some(7)),
            Duration::from_secs(7),
            "Retry-After 优先"
        );
        assert_eq!(backoff_delay(4, Some(7)), Duration::from_secs(7));
        assert_eq!(backoff_delay(1, None), Duration::from_millis(500));
        assert_eq!(backoff_delay(2, None), Duration::from_millis(1_000));
        assert_eq!(backoff_delay(3, None), Duration::from_millis(2_000));
        assert_eq!(backoff_delay(4, None), Duration::from_millis(4_000));
        assert_eq!(backoff_delay(7, None), Duration::from_millis(32_000));
        assert_eq!(
            backoff_delay(8, None),
            Duration::from_millis(60_000),
            "500ms×2^7=64s → 60s 上限钳制"
        );
        assert_eq!(backoff_delay(99, None), Duration::from_millis(60_000));
    }

    /// drain 真的睡眠 tokio::time（max_sleep 钳制后仍按退避时长睡满）。
    #[tokio::test]
    async fn drain_sleeps_real_time_clamped_by_max_sleep() {
        let mut server = mockito::Server::new_async().await;
        // 永久 500：三次 drain 内不成功（每次 1 次尝试 → attempts 1..3）。
        let m = server
            .mock("POST", "/api/learn/review/k1")
            .with_status(503)
            .with_header("content-type", "application/json")
            .with_body(String::from(
                "{\"code\":\"EXTERNAL\",\"message\":\"mock 503\"}",
            ))
            .expect(3)
            .create_async()
            .await;
        let client = logged_client(&server).await;
        let p = pool().await;
        outbox::enqueue(
            &p,
            &outbox::ReviewEnqueue {
                card_id: String::from("k1"),
                grade: 1,
                client_computed_ease: 245,
                client_computed_interval_days: 1,
                client_computed_due_at: String::from("2026-11-30T10:00:00.000Z"),
                graded_at: String::from("2026-11-29T10:00:00.000Z"),
                batch_id: String::from("b-sleep"),
            },
        )
        .await
        .unwrap();
        let clamp = Duration::from_millis(120);
        let started = std::time::Instant::now();
        for _ in 0..3 {
            let report = drain(&client, &p, clamp).await.expect("drain");
            assert_eq!(report.retried, 1);
        }
        let elapsed = started.elapsed();
        // 3 次 × clamp(120ms, 500ms)=120ms（未钳到 0）。
        assert!(
            elapsed >= Duration::from_millis(300),
            "应睡眠约 360ms，实测 {elapsed:?}"
        );
        let row = outbox::get(&p, 1).await.unwrap().unwrap();
        assert_eq!(row.attempts, 3);
        assert_eq!(row.pushed, 0, "预算内未转死信");
        m.assert_async().await;
    }

    /// 8 次后死信：attempts 达 OUTBOX_MAX_ATTEMPTS → pushed=-1（待人工），不再睡眠。
    #[tokio::test]
    async fn drain_dead_letters_after_eight_attempts() {
        let mut server = mockito::Server::new_async().await;
        let m = server
            .mock("POST", "/api/learn/review/k1")
            .with_status(500)
            .with_header("content-type", "application/json")
            .with_body(String::from(
                "{\"code\":\"INTERNAL_ERROR\",\"message\":\"mock 8x fail\"}",
            ))
            .expect(8)
            .create_async()
            .await;
        let client = logged_client(&server).await;
        let p = pool().await;
        outbox::enqueue(
            &p,
            &outbox::ReviewEnqueue {
                card_id: String::from("k1"),
                grade: 2,
                client_computed_ease: 250,
                client_computed_interval_days: 1,
                client_computed_due_at: String::from("2026-11-30T10:00:00.000Z"),
                graded_at: String::from("2026-11-29T10:00:00.000Z"),
                batch_id: String::from("b-dead"),
            },
        )
        .await
        .unwrap();
        for _ in 0..7 {
            drain(&client, &p, Duration::ZERO).await.expect("drain");
            let row = outbox::get(&p, 1).await.unwrap().unwrap();
            assert_eq!(row.pushed, 0, "前 7 次仍在重试预算内");
        }
        let report = drain(&client, &p, Duration::ZERO).await.expect("drain");
        assert_eq!(report.dead_lettered, 1);
        assert_eq!(report.retried, 1);
        let row = outbox::get(&p, 1).await.unwrap().unwrap();
        assert_eq!((row.pushed, row.attempts), (-1, 8));
        assert!(
            outbox::list_pending(&p, 10).await.unwrap().is_empty(),
            "死信不再待推"
        );
        m.assert_async().await;
    }

    /// 断点续复：重进同队列按 batch_id 排除已评卡（不重复出示）；新会话不复用批次。
    #[tokio::test]
    async fn resume_excludes_already_graded_in_batch() {
        let p = pool().await;
        seed_due(
            &p,
            &[
                card("k1", "d1", "2026-11-20T00:00:00.000Z"),
                card("k2", "d1", "2026-11-21T00:00:00.000Z"),
                card("k3", "d1", "2026-11-22T00:00:00.000Z"),
            ],
        )
        .await;
        // 本测试跨「open（真实 now 到期口径）→ grade → 再 open」步，两次 open 之间
        // 到期口径必须一致：grade 的评分时刻须用真实 Utc::now()（与 deck::list_due
        // 的 SQLite 'now' 同源），使 SM-2 重排后的 due_at = now+1d 恒晚于后续 open
        // 的真实 now——固定 fixed_now 会让本测试随真实时间推移必然失败（时间炸弹：
        // 真实 now 越过 fixed_now+interval 后已评卡重新到期）。本测试不断言 grade
        // 的 due/时间字符串（那些由 flip_grade_next_three_steps 以 fixed_now 钉死），
        // 故此处无确定性损失。
        let graded_at = Utc::now();
        let mut first = SessionQueue::open(&p, "u1", None).await.expect("open");
        first.grade(&p, 2, None, graded_at).await.expect("评 k1");
        first.advance();
        first.grade(&p, 1, None, graded_at).await.expect("评 k2");
        let batch = first.batch_id().to_string();
        assert_eq!(first.graded_count(), 2);

        // 同批复原：只剩 k3 未出示。
        let resumed = SessionQueue::resume(&p, "u1", None, &batch)
            .await
            .expect("resume");
        assert_eq!(resumed.batch_id(), batch, "复用原批次幂等键");
        assert_eq!(resumed.remaining_ids(), vec!["k3"], "已评卡不重复出示");

        // 换批次重进 = 新会话：已评卡因本地排期后移已不到期（评级即时生效），
        // 到期口径收敛到 k3；与原批次的差别由 batch_id 凭证体现（新 UUIDv4）。
        let fresh = SessionQueue::open(&p, "u1", None).await.expect("fresh");
        assert_ne!(fresh.batch_id(), batch, "新会话生成新 UUIDv4 批次");
        assert_eq!(
            fresh.remaining_ids(),
            vec!["k3"],
            "已评卡排期后移，不再到期（本地 SM-2 即时生效）"
        );
        assert_eq!(
            outbox::list_pending(&p, 100).await.unwrap().len(),
            2,
            "双写两条待推"
        );
    }

    /// 服务端到期批量兜底（limit 50 硬编码无游标）：只取 50，不冒充本地队列。
    #[tokio::test]
    async fn server_due_batch_respects_hardcoded_limit() {
        let mut server = mockito::Server::new_async().await;
        let items: Vec<serde_json::Value> = (0..60)
            .map(|i| {
                serde_json::json!({
                    "id": format!("s{i}"), "deckId": "d1", "userId": "u1",
                    "front": format!("面{i}"), "back": "背",
                    "ease": 250, "intervalDays": 0,
                    "dueAt": "2026-11-29T09:00:00",
                    "createdAt": "2026-11-01T09:00:00"
                })
            })
            .collect();
        let m = server
            .mock("GET", "/api/learn/review")
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(envelope(serde_json::json!({"items": items, "count": 60})))
            .expect(1)
            .create_async()
            .await;
        let client = logged_client(&server).await;
        let batch = server_due_batch(&client).await.expect("server batch");
        assert_eq!(batch.len(), SERVER_DUE_LIMIT);
        assert_eq!(batch[0].id, "s0");
        m.assert_async().await;
    }

    /// 客户端 UUIDv4 形态与唯一性（version-4/variant 位 + 批量不碰撞）。
    #[tokio::test]
    async fn client_uuid_v4_shape_and_uniqueness() {
        let mut seen = HashSet::new();
        for _ in 0..2000 {
            let id = new_client_uuid_v4();
            assert_eq!(id.len(), 36, "{id}");
            let parts: Vec<&str> = id.split('-').collect();
            assert_eq!(
                parts.iter().map(|p| p.len()).collect::<Vec<_>>(),
                vec![8, 4, 4, 4, 12]
            );
            assert!(id.chars().all(|c| c.is_ascii_hexdigit() || c == '-'));
            assert!(parts[2].starts_with('4'), "version 4: {id}");
            assert!(
                matches!(parts[3].as_bytes()[0], b'8' | b'9' | b'a' | b'b'),
                "variant 10: {id}"
            );
            assert!(seen.insert(id), "UUID 不应碰撞");
        }
    }

    /// ISO 归一口径（毫秒 + Z，与 DB TXT_NOW 可比序）。
    #[tokio::test]
    async fn iso_utc_matches_db_txt_now_format() {
        assert_eq!(iso_utc(fixed_now()), "2026-11-29T10:00:00.000Z");
        assert_eq!(
            iso_utc(fixed_now() + CDuration::days(46)),
            "2027-01-14T10:00:00.000Z"
        );
    }

    async fn quick_check_ok(p: &SqlitePool) -> String {
        crate::db::quick_check(p).await.unwrap()
    }
}

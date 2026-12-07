// learn review session queue (rule-22 split)
#[allow(unused_imports)]
use super::types::*;
#[allow(unused_imports)]
use crate::cards::CardDto;
#[allow(unused_imports)]
use crate::client::{LearnClient, LearnError};
#[allow(unused_imports)]
use crate::db::deck::{self, CardBrief, CardRow};
#[allow(unused_imports)]
use crate::db::outbox;
#[allow(unused_imports)]
use crate::db::review as review_log_db;
#[allow(unused_imports)]
use crate::db::review::ReviewLogRow;
#[allow(unused_imports)]
use crate::decks::db_err;
#[allow(unused_imports)]
use crate::sm2;
#[allow(unused_imports)]
use chrono::{DateTime, Utc};
#[allow(unused_imports)]
use hermitix_net::Queue;
#[allow(unused_imports)]
use serde::{Deserialize, Serialize};
#[allow(unused_imports)]
use sqlx::SqlitePool;
#[allow(unused_imports)]
use std::collections::HashSet;
#[allow(unused_imports)]
use std::time::Duration;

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

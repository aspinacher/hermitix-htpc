// learn cards common (rule-22 split)
#[allow(unused_imports)]
use super::types::*;
#[allow(unused_imports)]
use crate::client::{LearnClient, LearnError};
#[allow(unused_imports)]
use crate::db::deck::{self, CardRow};
#[allow(unused_imports)]
use crate::decks::{current_user_id, db_err};
#[allow(unused_imports)]
use hermitix_net::Queue;
#[allow(unused_imports)]
use serde::{Deserialize, Serialize};
#[allow(unused_imports)]
use sqlx::SqlitePool;

/// CardDto → 镜像行（本地不回滚语义，同 decks `deck_from_dto`）：
/// 服务端八列（id/deck_id/user_id/front/back/ease/interval_days/due_at）整体覆写；
/// 本地列（tags_json/lesson_id/lapses/last_grade/last_reviewed_at/share_code）服务端
/// 不承载 → 保留既有本地值，新行落零值默认（ease 由服务端给定）。
pub fn card_from_dto(dto: &CardDto, existing: Option<&CardRow>) -> CardRow {
    let mut row = existing.cloned().unwrap_or_else(|| CardRow {
        id: dto.id.clone(),
        deck_id: dto.deck_id.clone(),
        user_id: dto.user_id.clone(),
        front: dto.front.clone(),
        back: dto.back.clone(),
        tags_json: None,
        lesson_id: None,
        ease: dto.ease,
        interval_days: dto.interval_days,
        due_at: dto.due_at.clone(),
        lapses: 0,
        last_grade: None,
        last_reviewed_at: None,
        share_code: None,
        server_rev: 0,
        deleted: false,
        deleted_at: None,
    });
    row.id = dto.id.clone();
    row.deck_id = dto.deck_id.clone();
    row.user_id = dto.user_id.clone();
    row.front = dto.front.clone();
    row.back = dto.back.clone();
    row.ease = dto.ease;
    row.interval_days = dto.interval_days;
    row.due_at = dto.due_at.clone();
    row
}

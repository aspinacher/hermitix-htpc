// learn deck common (rule-22 split)

/// payload JSON 边界校验（card.tags_json）：非法 JSON 直接拒绝，避免缓存落下读取侧垃圾行。
pub fn validate_tags_json(tags: Option<&str>) -> Result<(), sqlx::Error> {
    match tags {
        Some(s) => serde_json::from_str::<serde_json::Value>(s)
            .map(|_| ())
            .map_err(|e| sqlx::Error::Protocol(format!("card tags_json 非合法 JSON: {e}"))),
        None => Ok(()),
    }
}

/// 复习队列简报（列表投影：id/deck_id/front/due_at + 调度态 SM-2 列）。
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct CardBrief {
    pub id: String,
    pub deck_id: String,
    pub front: String,
    pub due_at: String,
    pub ease: i64,
    pub interval_days: i64,
    pub lapses: i64,
}

// ====== deck（LRN-E13；owner 单写，共享成员走 deck_member） ======

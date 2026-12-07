// learn cards types (rule-22 split)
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

/// G3/T-LEARN-02 卡片列表上限保护（同 decks：服务端 ORDER BY created_at 全量无分页）。
pub const LIST_CAP: usize = 200;

/// front 长度上限（盘点 §5.2 前端拦截口径：超限本地拒绝，不等服务端报错）。
pub const FRONT_MAX: usize = 1000;

/// back 长度上限（同上）。
pub const BACK_MAX: usize = 2000;

/// card 全列 SELECT 投影（search 复用；created_at/updated_at 由 DB 自管不入行）。
pub const CARD_COLUMNS: &str = "id, deck_id, user_id, front, back, tags_json, lesson_id, ease, \
     interval_days, due_at, lapses, last_grade, last_reviewed_at, share_code, server_rev, \
     deleted, deleted_at";

/// 正文本校验（盘点 §3：服务端 POST cards 入参 {front,back} 非空 400；
/// §5.2 front ≤1000 / back ≤2000 **前端拦截**——本地前置拒绝省一次必败往返，
/// chars 计数防多字节截断误判）。返回去首尾空白后的正文。
pub fn validate_card_text(front: &str, back: &str) -> Result<(String, String), LearnError> {
    let front = front.trim();
    if front.is_empty() {
        return Err(LearnError::Validation(String::from("卡面不能为空")));
    }
    if front.chars().count() > FRONT_MAX {
        return Err(LearnError::Validation(format!("卡面不超过 {FRONT_MAX} 字")));
    }
    let back = back.trim();
    if back.is_empty() {
        return Err(LearnError::Validation(String::from("卡背不能为空")));
    }
    if back.chars().count() > BACK_MAX {
        return Err(LearnError::Validation(format!("卡背不超过 {BACK_MAX} 字")));
    }
    Ok((front.to_string(), back.to_string()))
}

/// Card DTO（盘点 §3：`Card{id,deckId,userId,front,back,ease,intervalDays,dueAt,createdAt}`
/// camelCase 平铺；POST 回 Card 实体=初值 ease=250/interval_days=0/due_at=now）。
/// tags/lesson_id 服务端无入口（G1 v1 纯文本，LRN-23 预留位不回填）。
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CardDto {
    pub id: String,
    pub deck_id: String,
    pub user_id: String,
    pub front: String,
    pub back: String,
    /// SM-2 初始 250（2.50×100；服务端建卡初值，容缺失默认同值）。
    #[serde(default = "default_ease")]
    pub ease: i64,
    #[serde(default)]
    pub interval_days: i64,
    pub due_at: String,
    #[serde(default)]
    pub created_at: Option<String>,
}

/// ease 默认 250（服务端建卡初值 1:1）。
fn default_ease() -> i64 {
    250
}

/// PUT cards/{id} 非实体回包（D-LEARN-03：`{id,updated:true}`，无 LWW 仲裁字段）。
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct CardUpdatedDto {
    pub id: String,
    pub updated: bool,
}

/// POST/PUT cards 请求体（{front,back}；json! 同族序列化，禁拼串）。
#[derive(Debug, Serialize)]
pub struct CardTextBody {
    pub front: String,
    pub back: String,
}

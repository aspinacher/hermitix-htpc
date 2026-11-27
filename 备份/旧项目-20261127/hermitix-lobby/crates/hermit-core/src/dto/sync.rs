use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// 参与跨端同步的共享实体类型（ADR-009）。
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum EntityType {
    Game,
    GameIdentity,
    Favorite,
    Tag,
    PlaySession,
    EmulatorProfileTemplate,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ChangeOp {
    Upsert,
    Delete,
}

/// 一条同步变更：payload 为实体 JSON；Delete 时 payload 为空。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Change {
    pub entity: EntityType,
    pub id: Uuid,
    pub op: ChangeOp,
    pub payload: Option<serde_json::Value>,
    pub updated_at: DateTime<Utc>,
    pub version: i64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SyncPullRequest {
    pub cursor: i64,
    #[serde(default = "default_pull_limit")]
    pub limit: u32,
}

fn default_pull_limit() -> u32 {
    500
}

#[derive(Debug, Clone, Serialize)]
pub struct SyncPullResponse {
    pub changes: Vec<Change>,
    pub next_cursor: i64,
    pub has_more: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SyncPushRequest {
    pub device_id: Uuid,
    pub changes: Vec<Change>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SyncPushResponse {
    pub accepted: Vec<Uuid>,
    pub conflicts: Vec<Change>,
    pub next_cursor: i64,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn change_roundtrips_through_json() {
        let c = Change {
            entity: EntityType::Game,
            id: Uuid::nil(),
            op: ChangeOp::Upsert,
            payload: Some(serde_json::json!({ "title": "Contra" })),
            updated_at: Utc::now(),
            version: 7,
        };
        let json = serde_json::to_string(&c).unwrap();
        let back: Change = serde_json::from_str(&json).unwrap();
        assert_eq!(back.entity, EntityType::Game);
        assert_eq!(back.version, 7);
    }

    #[test]
    fn pull_request_defaults_limit() {
        let r: SyncPullRequest = serde_json::from_str("{\"cursor\": 42}").unwrap();
        assert_eq!(r.cursor, 42);
        assert_eq!(r.limit, 500);
    }
}

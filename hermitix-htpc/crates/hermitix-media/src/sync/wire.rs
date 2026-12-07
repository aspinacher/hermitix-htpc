// media sync wire (rule-22 split)
#[allow(unused_imports)]
use serde::{Deserialize, Serialize};

/// push 变更线（服务端 #109 同构，删 updated_at 字段）：entity 单数 + entity_id +
/// op/version/payload；payload 恒为对象（delete=空对象墓碑），键 snake_case 原样
/// 透传（服务端 record 组件名 as-is）。序列化不出现 updated_at/id/camelCase。
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ChangeWire {
    pub entity: String,
    pub entity_id: String,
    pub op: String,
    pub payload: serde_json::Value,
    pub version: i64,
}

/// push 请求体（#109：服务端读 changes + 可选 force；device_id 服务端不读故不带）。
#[derive(Debug, serde::Serialize)]
pub struct PushReq {
    pub changes: Vec<ChangeWire>,
    pub force: bool,
}

/// push 响应（服务端实证 `PushResult`）：applied/rejected 计数 + rejects 原因串数组。
/// rejects 三种形态：`"unknown entity: X"` / `"missing entity_id for entity: X"` /
/// `"entity/entity_id: 原因"`（第三种可精确定位 outbox 行，前两种按实体名归属）。
#[derive(Debug, Deserialize)]
pub struct PushResp {
    // wire 字段：applied>0 → 整批视为已应用（mark_pushed 第一分支据此判定）
    pub applied: i64,
    #[allow(dead_code)] // wire 字段：服务端回报 rejected 计数；行级判定以 rejects 串为准
    pub rejected: i64,
    #[serde(default)]
    pub rejects: Vec<String>,
}

/// pull 响应（服务端实证 `PullResult`）：entities 双模式映射 + journal 游标水位。
#[derive(Debug, Deserialize)]
pub struct PullResp {
    pub entities: PullEntities,
    pub cursor: i64,
}

/// 双模式 entities（serde default 组合解析）：全量五桶 camelCase 行（缺桶=空 vec）
/// + 增量 changes 行（缺省空 vec）——两形态互斥出现，缺省即另一模式为空。
#[derive(Debug, Deserialize)]
pub struct PullEntities {
    #[serde(default)]
    pub games: Vec<serde_json::Value>,
    #[serde(default)]
    pub favorites: Vec<serde_json::Value>,
    #[serde(default)]
    pub tags: Vec<serde_json::Value>,
    #[serde(default)]
    pub game_tags: Vec<serde_json::Value>,
    #[serde(default)]
    pub emulator_profiles: Vec<serde_json::Value>,
    #[serde(default)]
    pub changes: Vec<JournalRow>,
}

/// 增量模式 journal 行（服务端实证 camelCase）：`payload` 为 JSON 字符串（需二次
/// parse，键本就 snake_case——journal 落库的是客户端推送时的 payload 原样）。
#[derive(Debug, Deserialize)]
pub struct JournalRow {
    #[allow(dead_code)] // wire 字段：行 id；游标水位由 resp.cursor 承载
    pub id: i64,
    #[allow(dead_code)] // wire 字段：租户归属（服务端已按 user 过滤，L-4）
    #[serde(rename = "userId", default)]
    pub user_id: i64,
    pub entity: String,
    #[serde(rename = "entityId")]
    pub entity_id: String,
    pub op: String,
    pub version: i64,
    pub payload: Option<String>,
    #[allow(dead_code)] // wire 字段：行更新时间；LWW 以 version 为准
    #[serde(rename = "updatedAt")]
    pub updated_at: Option<String>,
}

/// media_mark 增量规划行（payload 串二次 parse 产物；本地落地预留，D-MEDIA-SYNC-02）。
#[derive(Debug, Clone, PartialEq)]
pub struct MarkPlan {
    pub media_id: String,
    pub op: String,
    pub intro_secs: Option<i64>,
    pub outro_secs: Option<i64>,
    pub auto_detected: bool,
    pub version: i64,
}

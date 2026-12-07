// sync wire (rule-22 split)
#[allow(unused_imports)]
use super::shared::*;
#[allow(unused_imports)]
use serde::Deserialize;
#[allow(unused_imports)]
use std::collections::BTreeMap;

/// push 变更线格式（服务端实证 #109）：单数 entity + entity_id + op/version/payload。
/// `updated_at` 仅本地 apply 落库用，push 线不带（服务端按 entity_id/version 定位）。
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ChangeWire {
    pub entity: String,
    pub entity_id: String,
    pub op: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub payload: Option<serde_json::Value>,
    pub version: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<String>,
}

#[derive(Debug, serde::Serialize)]
pub struct PushReq {
    pub device_id: String,
    pub changes: Vec<ChangeWire>,
    pub force: bool,
}

/// push 响应（服务端实证 `PushResult`）：applied/rejected 计数 + rejects 原因串数组。
/// rejects 三种形态：`"unknown entity: X"` / `"missing entity_id for entity: X"` /
/// `"entity/entity_id: 原因"`（第三种可精确定位 outbox 行，前两种按实体名归属）。
#[derive(Debug, Deserialize)]
pub struct PushResp {
    #[allow(dead_code)] // wire 字段：服务端回报 applied 计数；行级判定以 rejects 串为准
    pub applied: i64,
    #[allow(dead_code)] // wire 字段：服务端回报 rejected 计数；行级判定以 rejects 串为准
    pub rejected: i64,
    #[serde(default)]
    pub rejects: Vec<String>,
}

/// pull 响应（服务端实证 `PullResult`）：entities 双模式映射 + journal 游标水位。
#[derive(Debug, Deserialize)]
pub struct PullResp {
    pub entities: BTreeMap<String, serde_json::Value>,
    pub cursor: i64,
}

/// 增量模式 journal 行（服务端实证 camelCase）：`payload` 为 JSON 字符串（需二次 parse，
/// 键本就 snake_case——journal 落库的是客户端推送时的 payload 原样）。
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
    #[serde(rename = "updatedAt")]
    pub updated_at: Option<String>,
}

pub enum Cmd {
    SetToken(String),
    ClearToken,
    Trigger,
}

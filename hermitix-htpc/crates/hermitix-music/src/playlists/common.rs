// music playlists common (rule-22 split)
#[allow(unused_imports)]
use super::types::*;
#[allow(unused_imports)]
use crate::client::{MusicClient, MusicError};
#[allow(unused_imports)]
use crate::db::{
    self, favorites,
    local::{self, QueueRow},
    playlists::{self, PlaylistRow, PlaylistTrackRow},
};
#[allow(unused_imports)]
use crate::library::{current_user_id, db_err, validate_id};
#[allow(unused_imports)]
use serde_json::Value;
#[allow(unused_imports)]
use sqlx::SqlitePool;

/// PlaylistDto → 镜像行（服务端四列覆写；shared 本地列保守保留——MUS-24 LWW 归属本地）。
pub fn playlist_from_dto(dto: &PlaylistDto, existing: Option<&PlaylistRow>) -> PlaylistRow {
    let mut row = existing.cloned().unwrap_or_else(|| PlaylistRow {
        id: dto.id.clone(),
        user_id: dto.user_id.clone(),
        name: dto.name.clone(),
        shared: false,
        created_at: None,
        deleted: false,
        deleted_at: None,
    });
    row.id = dto.id.clone();
    row.user_id = dto.user_id.clone();
    row.name = dto.name.clone();
    row.created_at = dto.created_at.clone();
    row
}

// ====== tx 内小件（§1.5 同库同事务支撑） ======

/// tx 内单调 client_seq（MAX+1；空表从 1 起）。
pub async fn next_client_seq(executor: &mut sqlx::SqliteConnection) -> Result<i64, MusicError> {
    let n: i64 = sqlx::query_scalar("SELECT COALESCE(MAX(client_seq), 0) + 1 FROM sync_outbox")
        .fetch_one(&mut *executor)
        .await
        .map_err(db_err)?;
    Ok(n)
}

/// outbox payload 序列化收口（禁 format! 裸拼 JSON——id 串（服务端实体 id 派生域）
/// 含引号/反斜杠时裸拼产出非法 JSON，同步引擎 from_str 解析失败即静默丢弃该 push
/// 意图；lobby D12 同族：json! 组串对任意字符串做 RFC 8259 转义）。
pub fn payload_json(value: &serde_json::Value) -> Result<String, MusicError> {
    serde_json::to_string(value).map_err(|e| MusicError::Internal(e.to_string()))
}

/// 同一 &mut tx 内：镜像 upsert + outbox 入队（§1.5 红线一处收口）。
pub async fn mirror_and_enqueue(
    tx: &mut sqlx::SqliteConnection,
    entity_type: &str,
    entity_id: &str,
    op: &str,
    payload: Option<&str>,
) -> Result<i64, MusicError> {
    let seq = next_client_seq(tx).await?;
    db::enqueue(tx, entity_type, entity_id, op, payload, seq, None)
        .await
        .map_err(db_err)
}

// ====== 读侧（本地优先 + 离线兜底） ======

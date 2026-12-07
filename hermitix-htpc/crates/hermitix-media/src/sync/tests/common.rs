#![cfg(test)]
use super::super::*;
use crate::db::outbox::{self, OutboxEntry};

pub async fn pool() -> SqlitePool {
    let p = crate::db::connect("sqlite::memory:").await.expect("pool");
    crate::db::run_migrations(&p).await.expect("migrations");
    p
}

pub async fn scalar_i64(pool: &SqlitePool, sql: &str) -> i64 {
    let row: Option<(i64,)> = sqlx::query_as(sql)
        .fetch_optional(pool)
        .await
        .expect("query");
    row.map(|(n,)| n).unwrap_or(0)
}

/// 入队一行并回读 id（attempts 可事后设定，模拟失败累积轮次）。
pub async fn enqueue_row(
    pool: &SqlitePool,
    entity_type: &str,
    entity_id: &str,
    op: &str,
    payload: Option<&str>,
    client_seq: i64,
) -> i64 {
    outbox::enqueue(pool, entity_type, entity_id, op, payload, client_seq, None)
        .await
        .expect("enqueue")
}

pub async fn set_attempts(pool: &SqlitePool, id: i64, attempts: i64) {
    sqlx::query("UPDATE sync_outbox SET attempts = ? WHERE id = ?")
        .bind(attempts)
        .bind(id)
        .execute(pool)
        .await
        .expect("set attempts");
}

/// (pushed, attempts, last_error) 行状态。
pub async fn row_state(pool: &SqlitePool, id: i64) -> (i64, i64, Option<String>) {
    let row: Option<(i64, i64, Option<String>)> =
        sqlx::query_as("SELECT pushed, attempts, last_error FROM sync_outbox WHERE id = ?")
            .bind(id)
            .fetch_optional(pool)
            .await
            .expect("read state");
    row.expect("row exists")
}

pub fn outbox_entry(id: i64, entity_type: &str, entity_id: &str) -> OutboxEntry {
    OutboxEntry {
        id,
        entity_type: String::from(entity_type),
        entity_id: String::from(entity_id),
        op: String::from("upsert"),
        payload: Some(String::from("{}")),
        client_seq: 1,
        base_cursor: None,
        attempts: 0,
    }
}

pub fn push_resp(applied: i64, rejects: &[&str]) -> PushResp {
    PushResp {
        applied,
        rejected: rejects.len() as i64,
        rejects: rejects.iter().map(|s| String::from(*s)).collect(),
    }
}

pub fn pull_resp(json: &str) -> PullResp {
    serde_json::from_str(json).expect("pull resp")
}

// ---------- 线格式钉死（服务端 #109 同构） ----------

#![cfg(test)]
#[allow(unused_imports)]
use super::super::outbox::*;
#[allow(unused_imports)]
use super::super::*;
#[allow(unused_imports)]
use hermitix_net::ws::WsEvent;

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

pub async fn scalar_str(pool: &SqlitePool, sql: &str) -> Option<String> {
    let row: Option<(String,)> = sqlx::query_as(sql)
        .fetch_optional(pool)
        .await
        .expect("query");
    row.map(|(s,)| s)
}

/// 入队一行并回读 id（attempts 可事后设定，模拟失败累积轮次）。
pub async fn enqueue_row(pool: &SqlitePool, entity: &str, eid: &str, attempts: i64) -> i64 {
    enqueue(
        pool,
        entity,
        eid,
        "upsert",
        Some("{\"k\":1}"),
        1,
        "0",
        false,
    )
    .await
    .expect("enqueue");
    if attempts > 0 {
        sqlx::query("UPDATE sync_outbox SET attempts = ? WHERE entity = ? AND entity_id = ?")
            .bind(attempts)
            .bind(entity)
            .bind(eid)
            .execute(pool)
            .await
            .expect("set attempts");
    }
    let row: (i64,) =
        sqlx::query_as("SELECT id FROM sync_outbox WHERE entity = ? AND entity_id = ?")
            .bind(entity)
            .bind(eid)
            .fetch_one(pool)
            .await
            .expect("read id");
    row.0
}

pub async fn row_state(pool: &SqlitePool, id: i64) -> (i64, i64, Option<String>) {
    let row: Option<(i64, i64, Option<String>)> =
        sqlx::query_as("SELECT pushed, attempts, last_error FROM sync_outbox WHERE id = ?")
            .bind(id)
            .fetch_optional(pool)
            .await
            .expect("read state");
    row.expect("row exists")
}

pub fn outbox_row(id: i64, entity: &str, eid: &str) -> OutboxRow {
    OutboxRow {
        id,
        entity: String::from(entity),
        entity_id: String::from(eid),
    }
}

pub fn wire(entity: &str, eid: &str, op: &str, version: i64) -> ChangeWire {
    ChangeWire {
        entity: String::from(entity),
        entity_id: String::from(eid),
        op: String::from(op),
        payload: None,
        version,
        updated_at: None,
    }
}

// ---------- 线格式钉死（服务端实证 #109） ----------

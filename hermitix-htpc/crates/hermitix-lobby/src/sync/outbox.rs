// sync outbox (rule-22 split)
#[allow(unused_imports)]
use super::platform::*;
#[allow(unused_imports)]
use super::shared::*;
#[allow(unused_imports)]
use super::wire::*;
#[allow(unused_imports)]
use crate::core::HermitError;
#[allow(unused_imports)]
use sqlx::SqlitePool;
#[allow(unused_imports)]
use std::collections::BTreeMap;

#[derive(Debug)]
pub struct OutboxRow {
    pub id: i64,
    pub entity: String,
    pub entity_id: String,
}

/// DB 阶段：读取待推送行并构造变更（#109 线格式：单数 entity + entity_id）。
/// 退避窗口（03 §5.1）：attempts>0 的失败行按 attempts 阶退避放行——主循环 3s/轮，
/// 折算窗口 attempts=1 → 2 轮（5s）、=2 → 10 轮（30s）、≥3 → 100 轮（5min）。
#[allow(clippy::type_complexity)]
pub(crate) async fn collect_outbox(
    pool: &SqlitePool,
    cycle: u64,
) -> Result<(Vec<OutboxRow>, Vec<ChangeWire>, bool), String> {
    let rows: Vec<(i64, String, String, String, Option<String>, i64, i64, bool)> = sqlx::query_as(
        "SELECT id, entity, entity_id, op, payload, version, attempts, force_flag FROM sync_outbox WHERE pushed = 0 ORDER BY id LIMIT 500",
    )
    .fetch_all(pool)
    .await
    .map_err(|e| format!("outbox read: {e}"))?;
    let mut changes: Vec<ChangeWire> = Vec::new();
    let mut out_rows: Vec<OutboxRow> = Vec::new();
    let mut force_batch = false;
    for (id, entity, entity_id, op, payload, version, attempts, force_flag) in rows {
        if attempts > 0 && !cycle.is_multiple_of(backoff_cycles(attempts)) {
            continue; // 退避窗口内，下轮再试
        }
        if force_flag {
            force_batch = true;
        }
        let payload_value = match &payload {
            Some(p) if !p.is_empty() => serde_json::from_str::<serde_json::Value>(p).ok(),
            _ => None,
        };
        changes.push(ChangeWire {
            entity: entity.clone(),
            entity_id: entity_id.clone(),
            op,
            payload: payload_value,
            version,
            updated_at: None, // push 线不带 updated_at（服务端按 entity_id/version 定位）
        });
        out_rows.push(OutboxRow {
            id,
            entity,
            entity_id,
        });
    }
    Ok((out_rows, changes, force_batch))
}

/// 重试退避窗口（轮数）：1s→5s→30s→5min 阶梯按 3s/轮折算（03 §5.1）。
pub(crate) fn backoff_cycles(attempts: i64) -> u64 {
    match attempts {
        0 => 1,
        1 => 2,   // ≥5s
        2 => 10,  // ≥30s
        _ => 100, // ≥5min（attempts≥3）
    }
}

/// HTTP 阶段（async）：经 AuthAdapter 门面推送（#109：force 置请求顶层）。
pub(crate) async fn push_http(
    client: &crate::client::AuthAdapter,
    changes: Vec<ChangeWire>,
    force: bool,
    token: &str,
) -> Result<PushResp, String> {
    client
        .post_json(
            "/api/sync/push",
            &PushReq {
                device_id: String::from("desktop"),
                changes,
                force,
            },
            Some(token),
        )
        .await
        .map_err(http_err)
}

/// DB 阶段：按 rejects 串分流（#109）：
/// - `"entity/entity_id: 原因"` 精确前缀定位 → mark_attempt（attempts+1 + last_error，
///   累计 8 次 → dead-letter `pushed=-1`）；
/// - `"unknown entity: X"` / `"missing entity_id for entity: X"` 按实体名归属（覆盖迁移前
///   遗留复数实体行：不命中则永卡批次）；
/// - 未命中 rejects 的行视为已应用 → `pushed=1`（服务端 push 幂等：LWW + 同 version 忽略，
///   重发已应用行无害，避免单条坏行卡死整批——旧料 #9 无预算永卡教训）。
pub(crate) async fn mark_pushed(
    pool: &SqlitePool,
    rows: &[OutboxRow],
    resp: &PushResp,
) -> Result<(), String> {
    for row in rows {
        let reason = reject_reason_for(row, &resp.rejects);
        match reason {
            Some(r) => {
                mark_attempt(pool, row.id, r).await?;
            }
            None => {
                sqlx::query("UPDATE sync_outbox SET pushed = 1 WHERE id = ?")
                    .bind(row.id)
                    .execute(pool)
                    .await
                    .map_err(|e| format!("outbox mark: {e}"))?;
            }
        }
    }
    Ok(())
}

/// 定位本行对应的 reject 串（可精确定位则优先；否则按实体名归属两种无 id 形态）。
pub(crate) fn reject_reason_for<'a>(row: &OutboxRow, rejects: &'a [String]) -> Option<&'a String> {
    let precise = format!("{}/{}", row.entity, row.entity_id);
    for r in rejects {
        if r.starts_with(&precise) && r.as_bytes().get(precise.len()) == Some(&b':') {
            return Some(r);
        }
    }
    // 无 id 形态：unknown entity: X（X=本行实体名）/ missing entity_id for entity: X（本行 id 空）
    for r in rejects {
        let unknown = r
            .strip_prefix("unknown entity: ")
            .map(|x| x.trim() == row.entity)
            .unwrap_or(false);
        let missing = r
            .strip_prefix("missing entity_id for entity: ")
            .map(|x| x.trim() == row.entity && row.entity_id.is_empty())
            .unwrap_or(false);
        if unknown || missing {
            return Some(r);
        }
    }
    None
}

/// 重试记账：attempts+1 + last_error 落原因；attempts 累计 8 次 → dead-letter
/// （`pushed=-1` 待人工，03 §5.1）。
pub(crate) async fn mark_attempt(pool: &SqlitePool, id: i64, err: &str) -> Result<(), String> {
    sqlx::query("UPDATE sync_outbox SET attempts = attempts + 1, last_error = ? WHERE id = ?")
        .bind(err)
        .bind(id)
        .execute(pool)
        .await
        .map_err(|e| format!("outbox attempt: {e}"))?;
    let attempts: Option<(i64,)> = sqlx::query_as("SELECT attempts FROM sync_outbox WHERE id = ?")
        .bind(id)
        .fetch_optional(pool)
        .await
        .map_err(|e| format!("outbox attempt read: {e}"))?;
    if let Some((a,)) = attempts {
        if a >= DEAD_LETTER_AFTER {
            sqlx::query("UPDATE sync_outbox SET pushed = -1 WHERE id = ?")
                .bind(id)
                .execute(pool)
                .await
                .map_err(|e| format!("outbox dead-letter: {e}"))?;
        }
    }
    Ok(())
}

/// DB 阶段：读 sync_state（全局 journal 游标 + full_resync 标志）。
pub(crate) async fn read_cursor(pool: &SqlitePool) -> Result<(i64, bool), String> {
    let row: Option<(i64, i64)> =
        sqlx::query_as("SELECT cursor, full_resync FROM sync_state WHERE entity = ?")
            .bind(CURSOR_ROW)
            .fetch_optional(pool)
            .await
            .map_err(|e| format!("cursor read: {e}"))?;
    Ok(row.map(|(c, f)| (c, f != 0)).unwrap_or((0, false)))
}

/// DB 阶段：写游标（只增不回退：SQL MAX 兜底）；写入即视为全量重拉完成，清 full_resync。
pub(crate) async fn write_cursor(pool: &SqlitePool, cursor: i64) -> Result<(), String> {
    sqlx::query(
        "INSERT INTO sync_state(entity, cursor, full_resync, updated_at) VALUES(?, ?, 0, strftime('%Y-%m-%dT%H:%M:%fZ','now')) ON CONFLICT(entity) DO UPDATE SET cursor = MAX(sync_state.cursor, excluded.cursor), full_resync = 0, updated_at = excluded.updated_at",
    )
    .bind(CURSOR_ROW)
    .bind(cursor)
    .execute(pool)
    .await
    .map(|_| ())
    .map_err(|e| format!("cursor save: {e}"))
}

/// 游标回退检测（03 §5.2：pull 响应 cursor 小于本地 → 丢弃响应 + full_resync=1 全量重拉）。
/// stored=0（首拉/全量模式）不做回退判定——全量响应 cursor 即最新水位。
pub(crate) fn should_full_resync(stored: i64, resp_cursor: i64) -> bool {
    stored > 0 && resp_cursor < stored
}

/// DB 阶段：标记全量重拉（游标不清零——只增不回退；full_resync=1 使下一轮 pull 以
/// cursor=0 拉快照，03 §5.2）。
pub(crate) async fn mark_full_resync(pool: &SqlitePool) -> Result<(), String> {
    sqlx::query(
        "INSERT INTO sync_state(entity, cursor, full_resync, updated_at) VALUES(?, 0, 1, strftime('%Y-%m-%dT%H:%M:%fZ','now')) ON CONFLICT(entity) DO UPDATE SET full_resync = 1, updated_at = excluded.updated_at",
    )
    .bind(CURSOR_ROW)
    .execute(pool)
    .await
    .map(|_| ())
    .map_err(|e| format!("full_resync mark: {e}"))
}

/// HTTP 阶段（async）：经 AuthAdapter 门面拉取（#109：响应 {entities, cursor} 双模式）。
pub(crate) async fn pull_http(
    client: &crate::client::AuthAdapter,
    token: &str,
    cursor: i64,
) -> Result<PullResp, String> {
    client
        .get_json(&format!("/api/sync/pull?cursor={cursor}&limit=500"), token)
        .await
        .map_err(http_err)
}

/// DB 阶段：双模式应用 pull 响应（#109）。
/// - 全量（full_mode，请求 cursor<=0）：entities 复数桶 + 空 changes；桶行键 camelCase，
///   先归一 snake_case 再走统一 apply（deleted 标志转 op=delete）；
/// - 增量：仅 changes=[JournalRow]；payload 为 JSON 字符串（二次 parse，键 snake_case）。
pub(crate) async fn apply_and_save(
    pool: &SqlitePool,
    resp: &PullResp,
    full_mode: bool,
) -> Result<(), String> {
    if full_mode {
        for (bucket, rows) in &resp.entities {
            let Some(entity) = singular_of(bucket) else {
                continue;
            };
            let Some(arr) = rows.as_array() else { continue };
            for row in arr {
                let payload = camel_to_snake(row);
                let deleted = payload
                    .get("deleted")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                let entity_id = if entity == "game_tag" {
                    let g = payload
                        .get("game_id")
                        .and_then(|v| v.as_str())
                        .unwrap_or("");
                    let t = payload.get("tag_id").and_then(|v| v.as_str()).unwrap_or("");
                    format!("{g}:{t}")
                } else {
                    payload
                        .get("id")
                        .and_then(|v| v.as_str())
                        .unwrap_or_default()
                        .to_string()
                };
                let op = if deleted {
                    String::from("delete")
                } else {
                    String::from("upsert")
                };
                let version = payload.get("version").and_then(|v| v.as_i64()).unwrap_or(1);
                let updated_at = payload
                    .get("updated_at")
                    .and_then(|v| v.as_str())
                    .map(String::from);
                apply_change(
                    pool,
                    &ChangeWire {
                        entity: String::from(entity),
                        entity_id,
                        op,
                        payload: Some(payload),
                        version,
                        updated_at,
                    },
                )
                .await;
            }
        }
    } else if let Some(changes) = resp.entities.get("changes") {
        let rows: Vec<JournalRow> = serde_json::from_value(changes.clone()).unwrap_or_default();
        for r in rows {
            let payload = r
                .payload
                .as_deref()
                .and_then(|s| serde_json::from_str::<serde_json::Value>(s).ok());
            apply_change(
                pool,
                &ChangeWire {
                    entity: r.entity,
                    entity_id: r.entity_id,
                    op: r.op,
                    payload,
                    version: r.version,
                    updated_at: r.updated_at,
                },
            )
            .await;
        }
    }
    Ok(())
}

/// 应用单条变更（#109：entity 单数白名单分发；op=delete 走墓碑/软删，payload.deleted 同效）。
pub(crate) async fn apply_change(pool: &SqlitePool, c: &ChangeWire) {
    let deleted = c.op == "delete"
        || c.payload
            .as_ref()
            .and_then(|p| p.get("deleted"))
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
    let _ = match (c.entity.as_str(), deleted) {
        ("game", false) => upsert_game(pool, c).await,
        ("game", true) => delete_simple(pool, "games", c).await,
        ("favorite", false) => upsert_simple(pool, "favorites", c, &["game_id"]).await,
        ("favorite", true) => delete_simple(pool, "favorites", c).await,
        ("tag", false) => upsert_simple(pool, "tags", c, &["name", "color"]).await,
        ("tag", true) => delete_simple(pool, "tags", c).await,
        ("game_tag", false) => apply_game_tag(pool, c).await,
        ("game_tag", true) => delete_game_tag(pool, c).await,
        ("emulator_profile", false) => apply_emulator_profile(pool, c).await,
        ("emulator_profile", true) => delete_emulator_profile_sync(pool, c).await,
        _ => Ok(()), // 名单外实体（服务端白名单同口径，不会到达）
    };
}

pub(crate) async fn upsert_game(pool: &SqlitePool, c: &ChangeWire) -> Result<(), String> {
    let Some(p) = &c.payload else { return Ok(()) };
    let id = p
        .get("id")
        .and_then(|v| v.as_str())
        .unwrap_or(c.entity_id.as_str());
    let title = p.get("title").and_then(|v| v.as_str()).unwrap_or("");
    let nt = p
        .get("normalized_title")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let summary = p.get("summary").and_then(|v| v.as_str());
    let release = p.get("release_date").and_then(|v| v.as_str());
    let cover = p.get("cover_url").and_then(|v| v.as_str());
    let rating = p.get("rating").and_then(|v| v.as_f64());
    let updated = p
        .get("updated_at")
        .and_then(|v| v.as_str())
        .or(c.updated_at.as_deref())
        .unwrap_or("");
    sqlx::query(
        "INSERT INTO games(id, title, normalized_title, summary, release_date, cover_url, rating, version, updated_at, deleted) VALUES(?,?,?,?,?,?,?,?,?,?) ON CONFLICT(id) DO UPDATE SET title=excluded.title, normalized_title=excluded.normalized_title, summary=excluded.summary, release_date=excluded.release_date, cover_url=excluded.cover_url, rating=excluded.rating, version=excluded.version, updated_at=excluded.updated_at, deleted=excluded.deleted WHERE excluded.version > games.version",
    )
    .bind(id)
    .bind(title)
    .bind(nt)
    .bind(summary)
    .bind(release)
    .bind(cover)
    .bind(rating)
    .bind(c.version)
    .bind(updated)
    .bind(false)
    .execute(pool)
    .await
    .map(|_| ())
    .map_err(|e| format!("apply game: {e}"))
}

/// 通用简单实体 upsert：列 = id + payload 中指定字段（snake_case 键=本地列名）+ version/updated_at/deleted。
pub(crate) async fn upsert_simple(
    pool: &SqlitePool,
    table: &str,
    c: &ChangeWire,
    fields: &[&str],
) -> Result<(), String> {
    let Some(p) = &c.payload else { return Ok(()) };
    let mut cols = vec![String::from("id")];
    let mut binds: Vec<String> = vec![c.entity_id.clone()];
    for f in fields {
        cols.push(String::from(*f));
        let v = p.get(*f).map(|v| match v {
            serde_json::Value::String(s) => s.clone(),
            serde_json::Value::Number(n) => n.to_string(),
            serde_json::Value::Null => String::new(),
            other => other.to_string(),
        });
        binds.push(v.unwrap_or_default());
    }
    cols.push(String::from("version"));
    binds.push(c.version.to_string());
    cols.push(String::from("updated_at"));
    binds.push(c.updated_at.clone().unwrap_or_default());
    cols.push(String::from("deleted"));
    binds.push(String::from("0"));
    let placeholders: Vec<&str> = cols.iter().map(|_| "?").collect();
    let updates: Vec<String> = cols.iter().map(|c| format!("{c}=excluded.{c}")).collect();
    let sql = format!(
        "INSERT INTO {table}({}) VALUES({}) ON CONFLICT(id) DO UPDATE SET {} WHERE excluded.version > {table}.version",
        cols.join(", "),
        placeholders.join(", "),
        updates.join(", "),
    );
    let mut q = sqlx::query(&sql);
    for b in &binds {
        q = q.bind(b);
    }
    q.execute(pool)
        .await
        .map(|_| ())
        .map_err(|e| format!("apply {table}: {e}"))
}

pub(crate) async fn delete_simple(
    pool: &SqlitePool,
    table: &str,
    c: &ChangeWire,
) -> Result<(), String> {
    let sql = format!("UPDATE {table} SET deleted = 1, version = ? WHERE id = ? AND version < ?");
    sqlx::query(&sql)
        .bind(c.version)
        .bind(&c.entity_id)
        .bind(c.version)
        .execute(pool)
        .await
        .map(|_| ())
        .map_err(|e| format!("delete {table}: {e}"))
}

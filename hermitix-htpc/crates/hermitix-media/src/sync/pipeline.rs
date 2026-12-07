// media sync pipeline (rule-22 split)
#[allow(unused_imports)]
use super::push;
#[allow(unused_imports)]
use super::wire::*;
#[allow(unused_imports)]
use super::BATCH_LIMIT;
#[allow(unused_imports)]
use super::{CURSOR_ENTITY, DEAD_LETTER_AFTER};
#[allow(unused_imports)]
use crate::client::MediaError;
#[allow(unused_imports)]
use crate::db::outbox::{self, OutboxEntry};
#[allow(unused_imports)]
use sqlx::SqlitePool;
#[allow(unused_imports)]
use std::collections::HashMap;

/// DB 错误 → MediaError（同步器内部 DB 失败归 Internal，不冒泡 sqlx 细节）。
pub fn db_err(e: sqlx::Error) -> MediaError {
    MediaError::Internal(format!("sync db: {e}"))
}

// ---------------------------------------------------------------- push 链

/// DB 阶段：读取待推行 + 构造变更（attempts 阶梯退避窗口过滤 + force 批次合并）。
/// 退避窗口（03 §5.1，3s/轮折算）：attempts=1 → 2 轮（5s）、=2 → 10 轮（30s）、
/// ≥3 → 100 轮（5min）；attempts=0 新行每轮放行。
pub async fn collect_outbox(
    pool: &SqlitePool,
    cycle: u64,
) -> Result<(Vec<OutboxEntry>, Vec<ChangeWire>, bool), MediaError> {
    let entries = outbox::list_pending(pool, BATCH_LIMIT)
        .await
        .map_err(db_err)?;
    // force_flag 批次合并（0001 预留列；当前无生产者置位，命中即整批 force）
    let forced: Vec<(i64,)> =
        sqlx::query_as("SELECT id FROM sync_outbox WHERE pushed = 0 AND force_flag != 0 LIMIT ?")
            .bind(BATCH_LIMIT)
            .fetch_all(pool)
            .await
            .map_err(db_err)?;
    let forced: HashMap<i64, ()> = forced.into_iter().map(|(id,)| (id, ())).collect();
    let mut kept: Vec<OutboxEntry> = Vec::new();
    let mut changes: Vec<ChangeWire> = Vec::new();
    let mut force_batch = false;
    for entry in entries {
        if entry.attempts > 0 && !cycle.is_multiple_of(backoff_cycles(entry.attempts)) {
            continue; // 退避窗口内，下轮再试
        }
        if forced.contains_key(&entry.id) {
            force_batch = true;
        }
        changes.push(push::to_wire(&entry)?);
        kept.push(entry);
    }
    Ok((kept, changes, force_batch))
}

/// 重试退避窗口（轮数）：1s→5s→30s→5min 阶梯按 3s/轮折算（03 §5.1）。
pub fn backoff_cycles(attempts: i64) -> u64 {
    match attempts {
        0 => 1,
        1 => 2,   // ≥5s
        2 => 10,  // ≥30s
        _ => 100, // ≥5min（attempts≥3）
    }
}

/// DB 阶段：按响应三分支标记（applied>0 / rejects 空 → 整批 pushed=1；否则逐条
/// reject 分类处理）：
/// - 精确前缀 `"entity_type/entity_id: 原因"`（冒号校验）/ missing entity_id →
///   `mark_attempt`（attempts+1 + last_error，8 次 dead-letter）；
/// - `"unknown entity: 本行实体名"` 特判 → attempts 不动 + last_error 记因，永驻
///   pending（等待服务端注册语义；8 次 dead-letter 只对真校验类 reject 计数）；
/// - 未命中 rejects 的行视为已应用 → pushed=1（服务端 push 幂等：LWW + 同 version
///   忽略，重发已应用行无害，避免单条坏行卡死整批）。
pub async fn mark_pushed(
    pool: &SqlitePool,
    entries: &[OutboxEntry],
    resp: &PushResp,
) -> Result<(), MediaError> {
    if resp.applied > 0 || resp.rejects.is_empty() {
        let ids: Vec<i64> = entries.iter().map(|e| e.id).collect();
        outbox::mark_pushed(pool, &ids).await.map_err(db_err)?;
        return Ok(());
    }
    for entry in entries {
        match reject_reason_for(entry, &resp.rejects) {
            None => {
                outbox::mark_pushed(pool, &[entry.id])
                    .await
                    .map_err(db_err)?;
            }
            Some(reason) => {
                if is_unknown_entity_reject(reason, &entry.entity_type) {
                    // 特判：只记因不计数（attempts 不动、永驻 pending）
                    sqlx::query("UPDATE sync_outbox SET last_error = ? WHERE id = ?")
                        .bind(reason)
                        .bind(entry.id)
                        .execute(pool)
                        .await
                        .map_err(db_err)?;
                } else {
                    mark_attempt(pool, entry.id, reason).await?;
                }
            }
        }
    }
    Ok(())
}

/// 定位本行对应的 reject 串（可精确定位则优先；否则按实体名归属两种无 id 形态）。
pub fn reject_reason_for<'a>(entry: &OutboxEntry, rejects: &'a [String]) -> Option<&'a String> {
    let precise = format!("{}/{}", entry.entity_type, entry.entity_id);
    for r in rejects {
        if r.starts_with(&precise) && r.as_bytes().get(precise.len()) == Some(&b':') {
            return Some(r);
        }
    }
    // 无 id 形态：unknown entity: X（X=本行实体名）/ missing entity_id for entity: X（本行 id 空）
    for r in rejects {
        let unknown = r
            .strip_prefix("unknown entity: ")
            .map(|x| x.trim() == entry.entity_type)
            .unwrap_or(false);
        let missing = r
            .strip_prefix("missing entity_id for entity: ")
            .map(|x| x.trim() == entry.entity_type && entry.entity_id.is_empty())
            .unwrap_or(false);
        if unknown || missing {
            return Some(r);
        }
    }
    None
}

/// unknown entity 特判判定：reject 原文命中 `"unknown entity: "` 精确前缀且实体名
/// 属本行（单数 media_mark 或复数遗留 media_marks 都算——都不卡死批次）。
pub fn is_unknown_entity_reject(reason: &str, entity_type: &str) -> bool {
    reason
        .strip_prefix("unknown entity: ")
        .map(|x| x.trim() == entity_type)
        .unwrap_or(false)
}

/// 重试记账：attempts+1 + last_error 落原因；attempts 累计 8 次 → dead-letter
/// （`pushed=-1` 待人工，03 §5.1）。
pub async fn mark_attempt(pool: &SqlitePool, id: i64, err: &str) -> Result<(), MediaError> {
    outbox::mark_attempt(pool, id, err).await.map_err(db_err)?;
    let attempts: Option<(i64,)> = sqlx::query_as("SELECT attempts FROM sync_outbox WHERE id = ?")
        .bind(id)
        .fetch_optional(pool)
        .await
        .map_err(db_err)?;
    if let Some((a,)) = attempts {
        if a >= DEAD_LETTER_AFTER {
            sqlx::query("UPDATE sync_outbox SET pushed = -1 WHERE id = ?")
                .bind(id)
                .execute(pool)
                .await
                .map_err(db_err)?;
        }
    }
    Ok(())
}

// ---------------------------------------------------------------- pull 链

/// DB 阶段：读 sync_state（media_mark 行：journal 游标 + full_resync 标志）。
/// 无行 = 首拉（cursor=0 全量快照）。
pub async fn read_cursor(pool: &SqlitePool) -> Result<(i64, bool), MediaError> {
    let row: Option<(i64, i64)> =
        sqlx::query_as("SELECT cursor, full_resync FROM sync_state WHERE entity_type = ?")
            .bind(CURSOR_ENTITY)
            .fetch_optional(pool)
            .await
            .map_err(db_err)?;
    Ok(row.map(|(c, f)| (c, f != 0)).unwrap_or((0, false)))
}

/// DB 阶段：写游标（只增不回退：SQL MAX 兜底）；写入即视为本轮拉取完成，
/// 清 full_resync（游标不清零）。
pub async fn write_cursor(pool: &SqlitePool, cursor: i64) -> Result<(), MediaError> {
    sqlx::query(
        "INSERT INTO sync_state(entity_type, cursor, full_resync, updated_at) \
         VALUES(?, ?, 0, strftime('%Y-%m-%dT%H:%M:%fZ','now')) \
         ON CONFLICT(entity_type) DO UPDATE SET \
         cursor = MAX(sync_state.cursor, excluded.cursor), full_resync = 0, \
         updated_at = excluded.updated_at",
    )
    .bind(CURSOR_ENTITY)
    .bind(cursor)
    .execute(pool)
    .await
    .map_err(db_err)?;
    Ok(())
}

/// 游标回退检测（03 §5.2：pull 响应 cursor 小于本地 → 丢弃响应 + full_resync=1
/// 全量重拉）。stored=0（首拉/全量模式）不做回退判定——全量响应 cursor 即最新水位。
pub fn should_full_resync(stored: i64, resp_cursor: i64) -> bool {
    stored > 0 && resp_cursor < stored
}

/// DB 阶段：标记全量重拉（游标不清零——只增不回退；full_resync=1 使下一轮 pull
/// 以 cursor=0 拉快照，03 §5.2）。
pub async fn mark_full_resync(pool: &SqlitePool) -> Result<(), MediaError> {
    sqlx::query(
        "INSERT INTO sync_state(entity_type, cursor, full_resync, updated_at) \
         VALUES(?, 0, 1, strftime('%Y-%m-%dT%H:%M:%fZ','now')) \
         ON CONFLICT(entity_type) DO UPDATE SET full_resync = 1, \
         updated_at = excluded.updated_at",
    )
    .bind(CURSOR_ENTITY)
    .execute(pool)
    .await
    .map_err(db_err)?;
    Ok(())
}

/// 双模式预处理（本地落地全部预留，D-MEDIA-SYNC-02）：全量 → 桶归一化行数；
/// 增量 → LWW 规划行数。返回计数供调用方/测试观测（不落库、不写游标）。
pub fn apply_pull(resp: &PullResp, full_mode: bool) -> usize {
    if full_mode {
        normalize_snapshot(resp).len()
    } else {
        plan_incremental(resp).len()
    }
}

/// 全量快照归一化：五桶行 camelCase→snake + 复数桶名→单数实体名（singular_of）。
/// 返回 (实体名, snake payload) 序列。
/// TODO(M3-c+)：分发落地预留（D-MEDIA-SYNC-02）——media 域无 game/favorite/tag/
/// emulator_profile 本地表，且服务端 entities 未注册 media_marks 桶（媒体库投影经
/// library/detail 常态拉取，不走 sync 全量桶）；禁臆造 media_marks 落地逻辑。
pub fn normalize_snapshot(resp: &PullResp) -> Vec<(String, serde_json::Value)> {
    let buckets: [(&str, &[serde_json::Value]); 5] = [
        ("games", &resp.entities.games),
        ("favorites", &resp.entities.favorites),
        ("tags", &resp.entities.tags),
        ("game_tags", &resp.entities.game_tags),
        ("emulator_profiles", &resp.entities.emulator_profiles),
    ];
    let mut out = Vec::new();
    for (bucket, rows) in buckets {
        let Some(entity) = singular_of(bucket) else {
            continue;
        };
        for row in rows {
            out.push((String::from(entity), camel_to_snake(row)));
        }
    }
    out
}

/// 增量规划：changes 逐行 → parse_mark_change（payload JSON 串二次 parse）+ 按
/// media_id LWW 过滤（同实体旧 version 忽略）。非 media_mark 实体行跳过
/// （服务端 journal 未注册该实体，不会到达）。
pub fn plan_incremental(resp: &PullResp) -> Vec<MarkPlan> {
    let mut last_version: HashMap<String, i64> = HashMap::new();
    let mut plans: Vec<MarkPlan> = Vec::new();
    for row in &resp.entities.changes {
        if row.entity != "media_mark" {
            continue;
        }
        let Some(plan) = parse_mark_change(row) else {
            continue;
        };
        if let Some(seen) = last_version.get(&plan.media_id) {
            if *seen >= plan.version {
                continue; // LWW：同 media_id 旧 version 忽略
            }
        }
        last_version.insert(plan.media_id.clone(), plan.version);
        plans.push(plan);
    }
    plans
}

/// media_mark 增量行 → 落地规划（payload JSON 串二次 parse；坏 JSON → None 跳过
/// 该行）。media_id 取 payload.media_id，delete 墓碑（payload 空）回落 entity_id
/// （生产者口径 entity_id=media_id）；两者皆空 → None。
/// TODO(M3-c+)：规划产物落 media_marks 表待服务端注册后兑现（D-MEDIA-SYNC-02），
/// 当前只解析不落地。
pub fn parse_mark_change(row: &JournalRow) -> Option<MarkPlan> {
    let payload = match row.payload.as_deref() {
        Some(s) => match serde_json::from_str::<serde_json::Value>(s) {
            Ok(v) => Some(v),
            Err(_) => return None, // 坏 JSON 跳过
        },
        None => None, // 墓碑：无 payload
    };
    let media_id = payload
        .as_ref()
        .and_then(|p| p.get("media_id"))
        .and_then(|v| v.as_str())
        .unwrap_or(row.entity_id.as_str());
    if media_id.is_empty() {
        return None;
    }
    Some(MarkPlan {
        media_id: String::from(media_id),
        op: row.op.clone(),
        intro_secs: payload
            .as_ref()
            .and_then(|p| p.get("intro_secs"))
            .and_then(|v| v.as_i64()),
        outro_secs: payload
            .as_ref()
            .and_then(|p| p.get("outro_secs"))
            .and_then(|v| v.as_i64()),
        auto_detected: payload
            .as_ref()
            .and_then(|p| p.get("auto_detected"))
            .and_then(|v| v.as_bool())
            .unwrap_or(false),
        version: row.version,
    })
}

// ---------------------------------------------------------------- 纯函数

/// camelCase 键 → snake_case（全量桶行归一：normalizedTitle→normalized_title 等；
/// 客户端推送与 journal 存储的 payload 本就是 snake_case，只有快照桶行是 camelCase）。
pub fn camel_key(k: &str) -> String {
    let mut s = String::with_capacity(k.len() + 4);
    for ch in k.chars() {
        if ch.is_ascii_uppercase() {
            s.push('_');
            s.push(ch.to_ascii_lowercase());
        } else {
            s.push(ch);
        }
    }
    s
}

pub fn camel_to_snake(v: &serde_json::Value) -> serde_json::Value {
    let Some(obj) = v.as_object() else {
        return v.clone();
    };
    let mut out = serde_json::Map::new();
    for (k, val) in obj {
        out.insert(camel_key(k), val.clone());
    }
    serde_json::Value::Object(out)
}

/// 全量快照复数桶键 → 单数实体名（服务端 #109 五桶 + media_marks 预留桶）。
/// media_marks 为预留：当前服务端 entities 不含该桶（D-MEDIA-SYNC-02）。
pub fn singular_of(bucket: &str) -> Option<&'static str> {
    match bucket {
        "games" => Some("game"),
        "favorites" => Some("favorite"),
        "tags" => Some("tag"),
        "game_tags" => Some("game_tag"),
        "emulator_profiles" => Some("emulator_profile"),
        "media_marks" => Some("media_mark"),
        _ => None,
    }
}

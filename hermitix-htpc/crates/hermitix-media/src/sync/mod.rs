//! 同步引擎（M3-c，范本 lobby #109 收口口径）：media_mark push-only 单实体。
//! - push：`POST /api/sync/push` 体 `{changes, force}`；changes 项
//!   `{entity, entity_id, op, payload, version}`——实体名单数（media 登记实体=
//!   media_mark），payload 键 snake_case、delete 墓碑为空对象；响应
//!   `{applied, rejected, rejects: Vec<String>}`（rejects 为字符串数组）。
//! - pull：`GET /api/sync/pull?cursor&limit` 响应 `{entities, cursor}` 双模式：
//!   cursor<=0 全量快照（复数桶 games/favorites/tags/game_tags/emulator_profiles，
//!   桶行 camelCase）+ cursor>0 增量（`changes=[JournalRow]`，camelCase，payload
//!   为 JSON 字符串需二次 parse，键本就 snake_case）。
//! - 游标：`sync_state` 单行（entity_type='media_mark'，0002 迁移）只增不回退；
//!   full_resync=1 → 下一轮 cursor=0 全量重拉，成功后清标志、游标不清零。
//! - 重试预算（03 §5.1）：attempts 阶退避（1s→5s→30s→5min），8 次入 dead-letter
//!   `pushed=-1`；**unknown entity 特判**：attempts 不动 + last_error 记因、永驻
//!   pending——media_mark 服务端未注册，拒收=等待注册语义（office 域 ADR-OFF-01
//!   同款先例），8 次 dead-letter 只对真校验类 reject 计数。
//! - push-only：pull 侧只记游标 + 预留桶分发（服务端 entities 未注册 media_marks
//!   桶 → 本地落地留 TODO，D-MEDIA-SYNC-02，禁臆造 media_marks 落地逻辑）。
//!
//! B1：HTTP 经 `crate::client::MediaClient`（hermitix-net ApiClient，Bearer 由
//! TokenStore 内部注入），禁 reqwest 直依赖；WS 触发留 TODO（本批不接线）。
pub mod push;

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use serde::Deserialize;
use sqlx::SqlitePool;

use hermitix_net::Queue;

use crate::client::{MediaClient, MediaError};
use crate::db::outbox::{self, OutboxEntry};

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
struct PushReq {
    changes: Vec<ChangeWire>,
    force: bool,
}

/// push 响应（服务端实证 `PushResult`）：applied/rejected 计数 + rejects 原因串数组。
/// rejects 三种形态：`"unknown entity: X"` / `"missing entity_id for entity: X"` /
/// `"entity/entity_id: 原因"`（第三种可精确定位 outbox 行，前两种按实体名归属）。
#[derive(Debug, Deserialize)]
struct PushResp {
    // wire 字段：applied>0 → 整批视为已应用（mark_pushed 第一分支据此判定）
    applied: i64,
    #[allow(dead_code)] // wire 字段：服务端回报 rejected 计数；行级判定以 rejects 串为准
    rejected: i64,
    #[serde(default)]
    rejects: Vec<String>,
}

/// pull 响应（服务端实证 `PullResult`）：entities 双模式映射 + journal 游标水位。
#[derive(Debug, Deserialize)]
struct PullResp {
    entities: PullEntities,
    cursor: i64,
}

/// 双模式 entities（serde default 组合解析）：全量五桶 camelCase 行（缺桶=空 vec）
/// + 增量 changes 行（缺省空 vec）——两形态互斥出现，缺省即另一模式为空。
#[derive(Debug, Deserialize)]
struct PullEntities {
    #[serde(default)]
    games: Vec<serde_json::Value>,
    #[serde(default)]
    favorites: Vec<serde_json::Value>,
    #[serde(default)]
    tags: Vec<serde_json::Value>,
    #[serde(default)]
    game_tags: Vec<serde_json::Value>,
    #[serde(default)]
    emulator_profiles: Vec<serde_json::Value>,
    #[serde(default)]
    changes: Vec<JournalRow>,
}

/// 增量模式 journal 行（服务端实证 camelCase）：`payload` 为 JSON 字符串（需二次
/// parse，键本就 snake_case——journal 落库的是客户端推送时的 payload 原样）。
#[derive(Debug, Deserialize)]
struct JournalRow {
    #[allow(dead_code)] // wire 字段：行 id；游标水位由 resp.cursor 承载
    id: i64,
    #[allow(dead_code)] // wire 字段：租户归属（服务端已按 user 过滤，L-4）
    #[serde(rename = "userId", default)]
    user_id: i64,
    entity: String,
    #[serde(rename = "entityId")]
    entity_id: String,
    op: String,
    version: i64,
    payload: Option<String>,
    #[allow(dead_code)] // wire 字段：行更新时间；LWW 以 version 为准
    #[serde(rename = "updatedAt")]
    updated_at: Option<String>,
}

/// media_mark 增量规划行（payload 串二次 parse 产物；本地落地预留，D-MEDIA-SYNC-02）。
#[derive(Debug, Clone, PartialEq)]
struct MarkPlan {
    media_id: String,
    op: String,
    intro_secs: Option<i64>,
    outro_secs: Option<i64>,
    auto_detected: bool,
    version: i64,
}

/// outbox 重试预算：attempts 累计达限入 dead-letter（`pushed=-1` 待人工，03 §5.1）。
const DEAD_LETTER_AFTER: i64 = 8;

/// `sync_state` 游标行键（0002 迁移 PK=entity_type，对齐 media outbox 口径；
/// media 单实体同步——journal 游标水位承载于 media_mark 行）。
const CURSOR_ENTITY: &str = "media_mark";

/// 待推批次上限（与服务端 limit 口径一致的保守值）。
const BATCH_LIMIT: i64 = 500;

/// pull limit（query 固定值）。
const PULL_LIMIT: &str = "500";

/// 轮询间隔（3s；退避窗口按 3s/轮折算：1s→5s→30s→5min ≈ 1/2/10/100 轮）。
const POLL_INTERVAL: Duration = Duration::from_secs(3);

/// push-only 同步引擎：pool + net 收敛态 MediaClient（Bearer 内部注入）。
/// `spawn` 后台托管 3s 轮询 `run_cycle`；调用方持 JoinHandle，drop 即中止。
pub struct SyncEngine {
    pool: SqlitePool,
    client: Arc<MediaClient>,
    cycle: AtomicU64,
}

impl SyncEngine {
    pub fn new(pool: SqlitePool, client: Arc<MediaClient>) -> Self {
        SyncEngine {
            pool,
            client,
            cycle: AtomicU64::new(0),
        }
    }

    /// 启动引擎：tokio 任务内 3s 间隔轮询 run_cycle（push/pull 各一次）。
    /// TODO(M3-c+)：WS 触发（hermitix-net SyncWsClient `/ws/sync` Push 事件 →
    /// 立即 run_cycle）待 net ws 会话在 media 域接线，本批不接、禁臆造。
    pub fn spawn(pool: SqlitePool, client: Arc<MediaClient>) -> tokio::task::JoinHandle<()> {
        let engine = Self::new(pool, client);
        tokio::spawn(async move {
            loop {
                if let Err(e) = engine.run_cycle().await {
                    eprintln!("[media-sync] cycle error: {e}");
                }
                tokio::time::sleep(POLL_INTERVAL).await;
            }
        })
    }

    /// 单轮推送：collect_outbox（attempts 退避窗口 + force 批次合并）→ post_json
    /// → mark_pushed（三分支）。
    pub async fn push_once(&self) -> Result<(), MediaError> {
        // cycle 从 1 起（与退避窗口折算口径一致：attempts>0 行不在 cycle=1 放行）
        let cycle = self.cycle.fetch_add(1, Ordering::Relaxed) + 1;
        let (entries, changes, force) = collect_outbox(&self.pool, cycle).await?;
        if changes.is_empty() {
            return Ok(());
        }
        let req = PushReq { changes, force };
        let resp = self
            .client
            .post_json::<PushResp, _>("/api/sync/push", &req, Queue::Background)
            .await?;
        mark_pushed(&self.pool, &entries, &resp).await
    }

    /// 单轮拉取：sync_state 游标（full_resync → cursor=0）→ get_query → 回退守卫
    /// （should_full_resync → 标记 full_resync 下轮重拉）→ apply 预处理（预留）
    /// → write_cursor（MAX 单调 + 清 full_resync）。
    pub async fn pull_once(&self) -> Result<(), MediaError> {
        let (stored, full_resync) = read_cursor(&self.pool).await?;
        let cursor = if full_resync { 0 } else { stored };
        let cursor_q = cursor.to_string();
        let resp = self
            .client
            .get_query::<PullResp>(
                "/api/sync/pull",
                &[("cursor", cursor_q.as_str()), ("limit", PULL_LIMIT)],
                Queue::Background,
            )
            .await?;
        // 游标回退（03 §5.2）：响应游标小于本地 → 丢弃响应 + full_resync=1 下轮全量重拉
        if should_full_resync(stored, resp.cursor) {
            return mark_full_resync(&self.pool).await;
        }
        let full_mode = cursor <= 0;
        apply_pull(&resp, full_mode);
        // MAX 兜底只增不回退；写入即视为本轮拉取完成，清 full_resync 标志
        write_cursor(&self.pool, resp.cursor).await
    }

    /// 一个完整轮次：先 push 后 pull（范本 lobby 序）。
    pub async fn run_cycle(&self) -> Result<(), MediaError> {
        self.push_once().await?;
        self.pull_once().await
    }
}

/// DB 错误 → MediaError（同步器内部 DB 失败归 Internal，不冒泡 sqlx 细节）。
fn db_err(e: sqlx::Error) -> MediaError {
    MediaError::Internal(format!("sync db: {e}"))
}

// ---------------------------------------------------------------- push 链

/// DB 阶段：读取待推行 + 构造变更（attempts 阶梯退避窗口过滤 + force 批次合并）。
/// 退避窗口（03 §5.1，3s/轮折算）：attempts=1 → 2 轮（5s）、=2 → 10 轮（30s）、
/// ≥3 → 100 轮（5min）；attempts=0 新行每轮放行。
async fn collect_outbox(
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
fn backoff_cycles(attempts: i64) -> u64 {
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
async fn mark_pushed(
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
fn reject_reason_for<'a>(entry: &OutboxEntry, rejects: &'a [String]) -> Option<&'a String> {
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
fn is_unknown_entity_reject(reason: &str, entity_type: &str) -> bool {
    reason
        .strip_prefix("unknown entity: ")
        .map(|x| x.trim() == entity_type)
        .unwrap_or(false)
}

/// 重试记账：attempts+1 + last_error 落原因；attempts 累计 8 次 → dead-letter
/// （`pushed=-1` 待人工，03 §5.1）。
async fn mark_attempt(pool: &SqlitePool, id: i64, err: &str) -> Result<(), MediaError> {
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
async fn read_cursor(pool: &SqlitePool) -> Result<(i64, bool), MediaError> {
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
async fn write_cursor(pool: &SqlitePool, cursor: i64) -> Result<(), MediaError> {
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
fn should_full_resync(stored: i64, resp_cursor: i64) -> bool {
    stored > 0 && resp_cursor < stored
}

/// DB 阶段：标记全量重拉（游标不清零——只增不回退；full_resync=1 使下一轮 pull
/// 以 cursor=0 拉快照，03 §5.2）。
async fn mark_full_resync(pool: &SqlitePool) -> Result<(), MediaError> {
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
fn apply_pull(resp: &PullResp, full_mode: bool) -> usize {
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
fn normalize_snapshot(resp: &PullResp) -> Vec<(String, serde_json::Value)> {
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
fn plan_incremental(resp: &PullResp) -> Vec<MarkPlan> {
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
fn parse_mark_change(row: &JournalRow) -> Option<MarkPlan> {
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
fn camel_key(k: &str) -> String {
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

fn camel_to_snake(v: &serde_json::Value) -> serde_json::Value {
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
fn singular_of(bucket: &str) -> Option<&'static str> {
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

#[cfg(test)]
mod tests {
    use super::*;

    /// 内存库 + 全量迁移（0001_init + 0002_sync_state）。
    async fn pool() -> SqlitePool {
        let p = crate::db::connect("sqlite::memory:").await.expect("pool");
        crate::db::run_migrations(&p).await.expect("migrations");
        p
    }

    async fn scalar_i64(pool: &SqlitePool, sql: &str) -> i64 {
        let row: Option<(i64,)> = sqlx::query_as(sql)
            .fetch_optional(pool)
            .await
            .expect("query");
        row.map(|(n,)| n).unwrap_or(0)
    }

    /// 入队一行并回读 id（attempts 可事后设定，模拟失败累积轮次）。
    async fn enqueue_row(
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

    async fn set_attempts(pool: &SqlitePool, id: i64, attempts: i64) {
        sqlx::query("UPDATE sync_outbox SET attempts = ? WHERE id = ?")
            .bind(attempts)
            .bind(id)
            .execute(pool)
            .await
            .expect("set attempts");
    }

    /// (pushed, attempts, last_error) 行状态。
    async fn row_state(pool: &SqlitePool, id: i64) -> (i64, i64, Option<String>) {
        let row: Option<(i64, i64, Option<String>)> =
            sqlx::query_as("SELECT pushed, attempts, last_error FROM sync_outbox WHERE id = ?")
                .bind(id)
                .fetch_optional(pool)
                .await
                .expect("read state");
        row.expect("row exists")
    }

    fn outbox_entry(id: i64, entity_type: &str, entity_id: &str) -> OutboxEntry {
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

    fn push_resp(applied: i64, rejects: &[&str]) -> PushResp {
        PushResp {
            applied,
            rejected: rejects.len() as i64,
            rejects: rejects.iter().map(|s| String::from(*s)).collect(),
        }
    }

    fn pull_resp(json: &str) -> PullResp {
        serde_json::from_str(json).expect("pull resp")
    }

    // ---------- 线格式钉死（服务端 #109 同构） ----------

    #[test]
    fn change_wire_serializes_singular_snake_no_extra_keys() {
        let c = ChangeWire {
            entity: String::from("media_mark"),
            entity_id: String::from("m1"),
            op: String::from("upsert"),
            payload: serde_json::json!({"media_id": "m1", "intro_secs": 90, "outro_secs": 180, "auto_detected": false}),
            version: 7,
        };
        let s = serde_json::to_string(&c).expect("ser");
        // push 线不带 updated_at、无旧线格式 id 字段、无 camelCase
        assert!(!s.contains("updated_at"), "{s}");
        assert!(!s.contains("entityId"), "{s}");
        let v: serde_json::Value = serde_json::from_str(&s).expect("re-de");
        let obj = v.as_object().expect("obj");
        assert!(!obj.contains_key("updated_at"));
        assert!(!obj.contains_key("id"));
        assert!(!obj.contains_key("entityId"));
        assert_eq!(
            obj.get("entity").and_then(|x| x.as_str()),
            Some("media_mark")
        );
        assert_eq!(obj.get("entity_id").and_then(|x| x.as_str()), Some("m1"));
        assert_eq!(obj.get("op").and_then(|x| x.as_str()), Some("upsert"));
        assert_eq!(obj.get("version").and_then(|x| x.as_i64()), Some(7));
        // payload 是 snake Value 原样透传（无二次归一、无 camelCase）
        let payload = obj
            .get("payload")
            .and_then(|x| x.as_object())
            .expect("payload");
        assert!(payload.contains_key("media_id"));
        assert!(payload.contains_key("intro_secs"));
        assert!(payload.contains_key("auto_detected"));
        assert!(!payload.contains_key("mediaId"));
    }

    #[test]
    fn change_wire_roundtrips_push_line() {
        let json = r#"{"entity":"media_mark","entity_id":"m1","op":"upsert","payload":{"media_id":"m1"},"version":3}"#;
        let c: ChangeWire = serde_json::from_str(json).expect("de");
        assert_eq!(c.entity, "media_mark");
        assert_eq!(c.entity_id, "m1");
        assert_eq!(c.op, "upsert");
        assert_eq!(c.version, 3);
        assert_eq!(
            c.payload.get("media_id").and_then(|v| v.as_str()),
            Some("m1")
        );
        // Roundtrip：再序列化不含 updated_at
        let s = serde_json::to_string(&c).expect("re-ser");
        assert!(!s.contains("updated_at"));
    }

    #[test]
    fn push_req_serializes_top_level_changes() {
        let req = PushReq {
            changes: vec![ChangeWire {
                entity: String::from("media_mark"),
                entity_id: String::from("m1"),
                op: String::from("upsert"),
                payload: serde_json::json!({}),
                version: 1,
            }],
            force: false,
        };
        let v = serde_json::to_value(&req).expect("ser");
        let changes = v
            .get("changes")
            .and_then(|x| x.as_array())
            .expect("changes");
        assert_eq!(changes.len(), 1);
        assert_eq!(
            changes[0].get("entity").and_then(|x| x.as_str()),
            Some("media_mark")
        );
        assert_eq!(
            changes[0].get("entity_id").and_then(|x| x.as_str()),
            Some("m1")
        );
    }

    #[test]
    fn push_resp_parses_rejects_string_array() {
        let json = r#"{"applied":2,"rejected":1,"rejects":["media_mark/m1: version conflict","unknown entity: media_mark"]}"#;
        let r: PushResp = serde_json::from_str(json).expect("de");
        assert_eq!(r.applied, 2);
        assert_eq!(r.rejected, 1);
        assert_eq!(r.rejects.len(), 2);
        assert_eq!(r.rejects[0], "media_mark/m1: version conflict");
        // rejects 缺省 = 空数组（无 reject 的正常批次）
        let r2: PushResp = serde_json::from_str(r#"{"applied":1,"rejected":0}"#).expect("de2");
        assert!(r2.rejects.is_empty());
    }

    #[test]
    fn pull_resp_parses_dual_modes() {
        // 全量：cursor<=0 → 五桶 camelCase（缺桶 default 空 vec）+ 空 changes
        let full = r#"{"entities":{"games":[{"id":"g1","normalizedTitle":"t"}],"favorites":[],"tags":[],"game_tags":[],"emulator_profiles":[]},"cursor":0}"#;
        let r: PullResp = serde_json::from_str(full).expect("de full");
        assert_eq!(r.cursor, 0);
        assert_eq!(r.entities.games.len(), 1);
        assert_eq!(r.entities.favorites.len(), 0);
        assert!(r.entities.changes.is_empty());
        // 缺桶全 default（只给 games 也能解析）
        let partial = r#"{"entities":{"games":[]},"cursor":0}"#;
        let rp: PullResp = serde_json::from_str(partial).expect("de partial");
        assert!(rp.entities.tags.is_empty() && rp.entities.changes.is_empty());
        // 增量：cursor>0 → changes=[JournalRow] camelCase + payload 串
        let inc = r#"{"entities":{"changes":[{"id":9,"userId":1,"entity":"media_mark","entityId":"m1","op":"upsert","version":7,"payload":"{\"media_id\":\"m1\",\"intro_secs\":90}","updatedAt":"9"}]},"cursor":13}"#;
        let r2: PullResp = serde_json::from_str(inc).expect("de inc");
        assert_eq!(r2.cursor, 13);
        assert!(r2.entities.games.is_empty(), "增量模式五桶为空");
        let rows = &r2.entities.changes;
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].entity, "media_mark");
        assert_eq!(rows[0].entity_id, "m1");
        assert_eq!(rows[0].op, "upsert");
        assert_eq!(rows[0].version, 7);
        assert_eq!(
            rows[0].payload.as_deref(),
            Some("{\"media_id\":\"m1\",\"intro_secs\":90}")
        );
        assert_eq!(rows[0].updated_at.as_deref(), Some("9"));
    }

    // ---------- backoff_cycles / collect_outbox：attempts 阶退避 + force 批次 ----------

    #[test]
    fn backoff_cycles_matches_03_5_1_ladder() {
        assert_eq!(backoff_cycles(0), 1);
        assert_eq!(backoff_cycles(1), 2); // ≥5s
        assert_eq!(backoff_cycles(2), 10); // ≥30s
        assert_eq!(backoff_cycles(3), 100); // ≥5min
        assert_eq!(backoff_cycles(8), 100);
    }

    #[tokio::test]
    async fn collect_outbox_backoff_windows() {
        let p = pool().await;
        let fresh = enqueue_row(&p, "media_mark", "m0", "upsert", Some("{}"), 1).await;
        let a1 = enqueue_row(&p, "media_mark", "m1", "upsert", Some("{}"), 2).await;
        let a2 = enqueue_row(&p, "media_mark", "m2", "upsert", Some("{}"), 3).await;
        let a3 = enqueue_row(&p, "media_mark", "m3", "upsert", Some("{}"), 4).await;
        set_attempts(&p, a1, 1).await;
        set_attempts(&p, a2, 2).await;
        set_attempts(&p, a3, 3).await;
        let ids = |entries: &[OutboxEntry]| -> Vec<i64> { entries.iter().map(|e| e.id).collect() };
        let (entries, changes, force) = collect_outbox(&p, 1).await.expect("collect");
        assert_eq!(ids(&entries), vec![fresh]); // attempts>0 全在退避窗口内
        assert_eq!(changes.len(), 1);
        assert_eq!(changes[0].entity, "media_mark"); // 单数实体
        assert_eq!(changes[0].entity_id, "m0");
        assert!(!force);
        let (entries, _, _) = collect_outbox(&p, 2).await.expect("collect");
        assert_eq!(ids(&entries), vec![fresh, a1]);
        let (entries, _, _) = collect_outbox(&p, 10).await.expect("collect");
        assert_eq!(ids(&entries), vec![fresh, a1, a2]);
        let (entries, _, _) = collect_outbox(&p, 100).await.expect("collect");
        assert_eq!(ids(&entries), vec![fresh, a1, a2, a3]);
        let (entries, _, _) = collect_outbox(&p, 200).await.expect("collect");
        assert_eq!(ids(&entries), vec![fresh, a1, a2, a3]); // 200%2/%10/%100 皆 0
    }

    #[tokio::test]
    async fn collect_outbox_force_flag_batches() {
        let p = pool().await;
        enqueue_row(&p, "media_mark", "m1", "upsert", Some("{}"), 1).await;
        enqueue_row(&p, "media_mark", "m2", "delete", None, 2).await;
        // 0001 预留列 force_flag（当前无生产者置位；测试直接置位验证批次合并）
        sqlx::query("UPDATE sync_outbox SET force_flag = 1 WHERE entity_id = 'm1'")
            .execute(&p)
            .await
            .expect("force");
        let (entries, changes, force) = collect_outbox(&p, 1).await.expect("collect");
        assert!(force, "批次内任一 force_flag 行 → 整批 force");
        assert_eq!(entries.len(), 2);
        assert_eq!(changes.len(), 2);
        // delete 墓碑 → 空对象 payload
        let del = changes.iter().find(|c| c.entity_id == "m2").expect("m2");
        assert_eq!(del.payload, serde_json::json!({}));
    }

    #[tokio::test]
    async fn collect_outbox_skips_dead_lettered_rows() {
        let p = pool().await;
        let id = enqueue_row(&p, "media_mark", "m1", "upsert", Some("{}"), 1).await;
        sqlx::query("UPDATE sync_outbox SET pushed = -1 WHERE id = ?")
            .bind(id)
            .execute(&p)
            .await
            .expect("dead");
        let (entries, changes, _) = collect_outbox(&p, 1).await.expect("collect");
        assert!(
            entries.is_empty() && changes.is_empty(),
            "dead-letter 行不再推"
        );
    }

    // ---------- reject_reason_for：三分支 + unknown entity 特判 ----------

    #[test]
    fn reject_reason_for_precise_prefix_requires_colon() {
        let r = outbox_entry(1, "media_mark", "m1");
        let rejects = vec![String::from("media_mark/m10: conflict")];
        assert!(
            reject_reason_for(&r, &rejects).is_none(),
            "前缀相同但 id 不同且无冒号分界，不得误命中"
        );
        let rejects = vec![String::from("media_mark/m1: version conflict")];
        assert_eq!(
            reject_reason_for(&r, &rejects).map(String::as_str),
            Some("media_mark/m1: version conflict")
        );
    }

    #[test]
    fn reject_reason_for_idless_forms() {
        // 复数遗留行按实体名归属（不卡批次）
        let legacy = outbox_entry(1, "media_marks", "m9");
        assert_eq!(
            reject_reason_for(&legacy, &[String::from("unknown entity: media_marks")])
                .map(String::as_str),
            Some("unknown entity: media_marks")
        );
        assert!(reject_reason_for(
            &outbox_entry(2, "media_mark", "m1"),
            &[String::from("unknown entity: media_marks")]
        )
        .is_none());
        // missing entity_id：本行 id 空才归属
        let empty = outbox_entry(3, "media_mark", "");
        assert_eq!(
            reject_reason_for(
                &empty,
                &[String::from("missing entity_id for entity: media_mark")]
            )
            .map(String::as_str),
            Some("missing entity_id for entity: media_mark")
        );
        assert!(reject_reason_for(
            &outbox_entry(4, "media_mark", "m1"),
            &[String::from("missing entity_id for entity: media_mark")]
        )
        .is_none());
        // 未命中 → None（视为已应用）
        assert!(reject_reason_for(
            &outbox_entry(5, "media_mark", "m1"),
            &[String::from("version: media_mark")] // 无冒号校验的伪前缀
        )
        .is_none());
    }

    #[test]
    fn unknown_entity_special_case_predicate() {
        assert!(is_unknown_entity_reject(
            "unknown entity: media_mark",
            "media_mark"
        ));
        // 复数遗留同样算 unknown entity 特判（都不卡死批次）
        assert!(is_unknown_entity_reject(
            "unknown entity: media_marks",
            "media_marks"
        ));
        // 别的实体名的 unknown entity 不算本行特判
        assert!(!is_unknown_entity_reject(
            "unknown entity: media_marks",
            "media_mark"
        ));
        // 精确 reject（真校验类）不算
        assert!(!is_unknown_entity_reject(
            "media_mark/m1: version conflict",
            "media_mark"
        ));
        assert!(!is_unknown_entity_reject(
            "missing entity_id for entity: media_mark",
            "media_mark"
        ));
    }

    // ---------- mark_pushed 三分支 + mark_attempt dead-letter + unknown 特判 ----------

    #[tokio::test]
    async fn mark_pushed_applied_branch_marks_all_pushed() {
        let p = pool().await;
        let m1 = enqueue_row(&p, "media_mark", "m1", "upsert", Some("{}"), 1).await;
        let m2 = enqueue_row(&p, "media_mark", "m2", "upsert", Some("{}"), 2).await;
        let entries = vec![
            outbox_entry(m1, "media_mark", "m1"),
            outbox_entry(m2, "media_mark", "m2"),
        ];
        // applied>0 → 整批 pushed=1（第一分支）
        mark_pushed(
            &p,
            &entries,
            &push_resp(1, &["media_mark/m1: version conflict"]),
        )
        .await
        .expect("mark");
        assert_eq!(row_state(&p, m1).await.0, 1);
        assert_eq!(row_state(&p, m2).await.0, 1);
    }

    #[tokio::test]
    async fn mark_pushed_empty_rejects_marks_all_pushed() {
        let p = pool().await;
        let m1 = enqueue_row(&p, "media_mark", "m1", "upsert", Some("{}"), 1).await;
        // rejects 空 → 整批 pushed=1（第二分支）
        mark_pushed(
            &p,
            &[outbox_entry(m1, "media_mark", "m1")],
            &push_resp(0, &[]),
        )
        .await
        .expect("mark");
        assert_eq!(row_state(&p, m1).await.0, 1);
    }

    #[tokio::test]
    async fn mark_pushed_precise_reject_marks_attempt_others_pushed() {
        let p = pool().await;
        let m1 = enqueue_row(&p, "media_mark", "m1", "upsert", Some("{}"), 1).await;
        let m2 = enqueue_row(&p, "media_mark", "m2", "upsert", Some("{}"), 2).await;
        let entries = vec![
            outbox_entry(m1, "media_mark", "m1"),
            outbox_entry(m2, "media_mark", "m2"),
        ];
        // 第三分支：逐条分类——精确 reject → mark_attempt；未命中 → 视为已应用
        mark_pushed(
            &p,
            &entries,
            &push_resp(0, &["media_mark/m1: version conflict"]),
        )
        .await
        .expect("mark");
        let (pushed, attempts, err) = row_state(&p, m1).await;
        assert_eq!(pushed, 0);
        assert_eq!(attempts, 1);
        assert_eq!(err.as_deref(), Some("media_mark/m1: version conflict"));
        assert_eq!(
            row_state(&p, m2).await.0,
            1,
            "未命中 rejects 的行视为已应用"
        );
    }

    #[tokio::test]
    async fn mark_attempt_dead_letters_after_eight() {
        let p = pool().await;
        let id = enqueue_row(&p, "media_mark", "m1", "upsert", Some("{}"), 1).await;
        for i in 0..8 {
            mark_attempt(&p, id, &format!("boom {i}"))
                .await
                .expect("attempt");
            if i < 7 {
                assert_eq!(row_state(&p, id).await.0, 0, "第 8 次前不得入 dead-letter");
            }
        }
        let (pushed, attempts, err) = row_state(&p, id).await;
        assert_eq!(pushed, -1, "attempts 累计 8 次 → dead-letter 待人工");
        assert_eq!(attempts, 8);
        assert_eq!(err.as_deref(), Some("boom 7"));
    }

    #[tokio::test]
    async fn unknown_entity_row_stays_pending_across_pushes() {
        let p = pool().await;
        let id = enqueue_row(&p, "media_mark", "m1", "upsert", Some("{}"), 1).await;
        let entries = [outbox_entry(id, "media_mark", "m1")];
        // 连推三次：attempts 不动、last_error 记因、永驻 pending（等待服务端注册语义）
        for _ in 0..3 {
            mark_pushed(&p, &entries, &push_resp(0, &["unknown entity: media_mark"]))
                .await
                .expect("mark");
            let (pushed, attempts, err) = row_state(&p, id).await;
            assert_eq!(pushed, 0, "永驻 pending（不进 dead-letter）");
            assert_eq!(attempts, 0, "unknown entity 特判不动 attempts");
            assert_eq!(err.as_deref(), Some("unknown entity: media_mark"));
        }
    }

    // ---------- 游标：只增不回退 + full_resync 生命周期 ----------

    #[tokio::test]
    async fn write_cursor_is_monotonic() {
        let p = pool().await;
        assert_eq!(read_cursor(&p).await.expect("read"), (0, false));
        write_cursor(&p, 100).await.expect("w1");
        assert_eq!(read_cursor(&p).await.expect("read"), (100, false));
        write_cursor(&p, 50).await.expect("w2"); // MAX 兜底：只增不回退
        assert_eq!(read_cursor(&p).await.expect("read"), (100, false));
        write_cursor(&p, 150).await.expect("w3");
        assert_eq!(read_cursor(&p).await.expect("read"), (150, false));
    }

    #[tokio::test]
    async fn full_resync_flag_lifecycle() {
        let p = pool().await;
        write_cursor(&p, 80).await.expect("w");
        mark_full_resync(&p).await.expect("resync");
        let (cursor, full) = read_cursor(&p).await.expect("read");
        assert_eq!(cursor, 80, "游标不清零（只增不回退）");
        assert!(full, "full_resync=1 → 下一轮 cursor=0 拉快照");
        write_cursor(&p, 120).await.expect("w2");
        let (cursor, full) = read_cursor(&p).await.expect("read2");
        assert_eq!(cursor, 120);
        assert!(!full, "写入即视为全量重拉完成，清标志");
    }

    #[test]
    fn should_full_resync_predicate() {
        assert!(should_full_resync(10, 5));
        assert!(!should_full_resync(0, 0), "首拉/全量模式不判定回退");
        assert!(!should_full_resync(10, 10));
        assert!(!should_full_resync(10, 20));
    }

    // ---------- apply 预处理：全量桶归一 + 增量 LWW 规划（落地预留） ----------

    #[test]
    fn normalize_snapshot_buckets_camel_to_snake_entities() {
        let resp = pull_resp(
            r##"{"entities":{
                "games":[{"id":"g1","title":"T","normalizedTitle":"t","coverUrl":"u"}],
                "favorites":[{"id":"f1","gameId":"g1"}],
                "tags":[{"id":"t1","name":"RPG","color":"#f00"}],
                "game_tags":[{"gameId":"g1","tagId":"t1"}],
                "emulator_profiles":[{"id":"p1","systemName":"NES","launchMode":"direct"}],
                "unknown_bucket":[{"id":"x"}]
            },"cursor":42}"##,
        );
        let normalized = normalize_snapshot(&resp);
        assert_eq!(
            normalized.len(),
            5,
            "五桶各一行；unknown_bucket 被类型化 entities 忽略"
        );
        let find = |entity: &str| {
            normalized
                .iter()
                .find(|(e, _)| e == entity)
                .map(|(_, v)| v.clone())
        };
        assert_eq!(
            find("game")
                .expect("game")
                .get("normalized_title")
                .and_then(|v| v.as_str()),
            Some("t")
        );
        assert_eq!(
            find("game")
                .expect("game")
                .get("cover_url")
                .and_then(|v| v.as_str()),
            Some("u")
        );
        assert_eq!(
            find("favorite")
                .expect("favorite")
                .get("game_id")
                .and_then(|v| v.as_str()),
            Some("g1")
        );
        assert_eq!(
            find("tag")
                .expect("tag")
                .get("color")
                .and_then(|v| v.as_str()),
            Some("#f00")
        );
        assert_eq!(
            find("game_tag")
                .expect("game_tag")
                .get("tag_id")
                .and_then(|v| v.as_str()),
            Some("t1")
        );
        assert_eq!(
            find("emulator_profile")
                .expect("emulator_profile")
                .get("system_name")
                .and_then(|v| v.as_str()),
            Some("NES")
        );
        // 增量模式（changes）不走归一化
        let inc = pull_resp(
            r#"{"entities":{"games":[],"changes":[{"id":1,"entity":"media_mark","entityId":"m1","op":"upsert","version":1,"payload":"{}"}]},"cursor":9}"#,
        );
        assert!(normalize_snapshot(&inc).is_empty());
    }

    #[test]
    fn plan_incremental_parses_payload_and_lww_filters_old_version() {
        let resp = pull_resp(
            r#"{"entities":{"changes":[
                {"id":1,"userId":7,"entity":"media_mark","entityId":"m1","op":"upsert","version":7,"payload":"{\"media_id\":\"m1\",\"intro_secs\":90,\"outro_secs\":180,\"auto_detected\":false}","updatedAt":"9"},
                {"id":2,"userId":7,"entity":"media_mark","entityId":"m1","op":"upsert","version":3,"payload":"{\"media_id\":\"m1\",\"intro_secs\":30}","updatedAt":"8"},
                {"id":3,"userId":7,"entity":"media_mark","entityId":"m2","op":"delete","version":2,"payload":null,"updatedAt":"9"},
                {"id":4,"userId":7,"entity":"media_item","entityId":"x1","op":"upsert","version":9,"payload":"{\"id\":\"x1\"}","updatedAt":"9"}
            ]},"cursor":10}"#,
        );
        let plans = plan_incremental(&resp);
        // 非 media_mark 实体行跳过；同 media_id LWW：v3 旧版本忽略
        assert_eq!(
            plans.len(),
            2,
            "m1@v7 + m2@v2（v3 被 LWW 丢弃，media_item 跳过）"
        );
        assert_eq!(plans[0].media_id, "m1");
        assert_eq!(plans[0].op, "upsert");
        assert_eq!(plans[0].version, 7);
        assert_eq!(plans[0].intro_secs, Some(90));
        assert_eq!(plans[0].outro_secs, Some(180));
        assert!(
            !plans[0].auto_detected,
            "payload 缺 auto_detected 键 → false"
        );
        assert_eq!(plans[1].media_id, "m2");
        assert_eq!(
            plans[1].op, "delete",
            "delete 墓碑 payload=null → entity_id 回落"
        );
        assert_eq!(plans[1].version, 2);
        assert_eq!(plans[1].intro_secs, None, "墓碑无字段");
        // 坏 payload JSON 行跳过；缺 media_id 回落 entity_id
        let bad = pull_resp(
            r#"{"entities":{"changes":[
                {"id":1,"entity":"media_mark","entityId":"m1","op":"upsert","version":1,"payload":"{not json"},
                {"id":2,"entity":"media_mark","entityId":"m2","op":"upsert","version":1,"payload":"{\"intro_secs\":5}"}
            ]},"cursor":3}"#,
        );
        let bad_plans = plan_incremental(&bad);
        assert_eq!(
            bad_plans.len(),
            1,
            "坏 JSON 行跳过；缺 media_id 回落 entity_id"
        );
        assert_eq!(bad_plans[0].media_id, "m2");
        assert_eq!(bad_plans[0].intro_secs, Some(5));
    }

    #[test]
    fn camel_key_and_singular_of() {
        assert_eq!(camel_key("normalizedTitle"), "normalized_title");
        assert_eq!(camel_key("id"), "id");
        assert_eq!(camel_key("launchMode"), "launch_mode");
        assert_eq!(camel_key("updatedAt"), "updated_at");
        assert_eq!(singular_of("games"), Some("game"));
        assert_eq!(singular_of("favorites"), Some("favorite"));
        assert_eq!(singular_of("tags"), Some("tag"));
        assert_eq!(singular_of("game_tags"), Some("game_tag"));
        assert_eq!(singular_of("emulator_profiles"), Some("emulator_profile"));
        assert_eq!(singular_of("media_marks"), Some("media_mark"), "预留桶分发");
        assert_eq!(singular_of("unknown_bucket"), None);
    }

    // ---------- mockito 契约回归（07 §490：进程内本地 server，禁依赖真实服务端） ----------

    #[tokio::test]
    async fn media_sync_push_media_mark_ok() {
        let mut server = mockito::Server::new_async().await;
        let m = server
            .mock("POST", "/api/sync/push")
            .with_status(200)
            .with_header("content-type", "application/json")
            .match_body(mockito::Matcher::PartialJson(
                serde_json::json!({"changes": [{"entity": "media_mark"}]}),
            ))
            .with_body(
                r#"{"code":"ok","message":"","traceId":"t_push","data":{"applied":1,"rejected":0,"rejects":[]}}"#,
            )
            .expect(1)
            .create_async()
            .await;
        let client = Arc::new(
            MediaClient::connect(server.url().as_str())
                .await
                .expect("client"),
        );
        let p = pool().await;
        let engine = SyncEngine::new(p, client);
        let id = enqueue_row(
            &engine.pool,
            "media_mark",
            "m1",
            "upsert",
            Some(r#"{"media_id":"m1","intro_secs":90,"outro_secs":180,"auto_detected":false}"#),
            1,
        )
        .await;
        engine.push_once().await.expect("push");
        assert_eq!(
            row_state(&engine.pool, id).await.0,
            1,
            "applied>0 → pushed=1"
        );
        m.assert_async().await;
    }

    #[tokio::test]
    async fn media_sync_push_unknown_entity_stays_pending() {
        let mut server = mockito::Server::new_async().await;
        let m = server
            .mock("POST", "/api/sync/push")
            .with_status(200)
            .with_header("content-type", "application/json")
            // 200 非 400：unknown entity 是 rejects 串，等待服务端注册语义
            .with_body(
                r#"{"code":"ok","message":"","traceId":"t_push","data":{"applied":0,"rejected":1,"rejects":["unknown entity: media_mark"]}}"#,
            )
            .expect(2)
            .create_async()
            .await;
        let client = Arc::new(
            MediaClient::connect(server.url().as_str())
                .await
                .expect("client"),
        );
        let p = pool().await;
        let engine = SyncEngine::new(p, client);
        let id = enqueue_row(
            &engine.pool,
            "media_mark",
            "m1",
            "upsert",
            Some(r#"{"media_id":"m1","intro_secs":90}"#),
            1,
        )
        .await;
        // 连推两次：attempts 不动、行仍 pending、last_error 记因
        for _ in 0..2 {
            engine.push_once().await.expect("push 不得因未知实体报错");
        }
        let (pushed, attempts, err) = row_state(&engine.pool, id).await;
        assert_eq!(pushed, 0, "永驻 pending（不进 dead-letter）");
        assert_eq!(attempts, 0, "unknown entity 特判 attempts 不动");
        assert_eq!(err.as_deref(), Some("unknown entity: media_mark"));
        m.assert_async().await;
    }

    #[tokio::test]
    async fn media_sync_pull_dual_modes_cursor_and_lww() {
        let mut server = mockito::Server::new_async().await;
        let full = server
            .mock("GET", "/api/sync/pull?cursor=0&limit=500")
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(
                r#"{"code":"ok","message":"","traceId":"t_pull","data":{"entities":{"games":[{"id":"g1","title":"T","normalizedTitle":"t","version":1}],"favorites":[],"tags":[]},"cursor":12}}"#,
            )
            .expect(1)
            .create_async()
            .await;
        let inc = server
            .mock("GET", "/api/sync/pull?cursor=10&limit=500")
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(
                r#"{"code":"ok","message":"","traceId":"t_pull","data":{"entities":{"changes":[{"id":9,"userId":1,"entity":"media_mark","entityId":"m1","op":"upsert","version":7,"payload":"{\"media_id\":\"m1\",\"intro_secs\":90,\"outro_secs\":180}","updatedAt":"9"},{"id":10,"userId":1,"entity":"media_mark","entityId":"m1","op":"upsert","version":3,"payload":"{\"media_id\":\"m1\",\"intro_secs\":30}","updatedAt":"8"}]},"cursor":13}}"#,
            )
            .expect(2)
            .create_async()
            .await;
        let client = Arc::new(
            MediaClient::connect(server.url().as_str())
                .await
                .expect("client"),
        );
        let p = pool().await;
        let engine = SyncEngine::new(p, Arc::clone(&client));
        // 全量模式直取（cursor=0，fresh pool）
        let r0: PullResp = client
            .get_query(
                "/api/sync/pull",
                &[("cursor", "0"), ("limit", "500")],
                Queue::Background,
            )
            .await
            .expect("pull full");
        assert_eq!(r0.cursor, 12);
        assert_eq!(r0.entities.games.len(), 1, "cursor<=0 → 全量快照复数桶");
        assert!(r0.entities.changes.is_empty());
        // 增量模式直取（cursor=10）：payload 串 + LWW 应用断言
        let r10: PullResp = client
            .get_query(
                "/api/sync/pull",
                &[("cursor", "10"), ("limit", "500")],
                Queue::Background,
            )
            .await
            .expect("pull inc");
        assert_eq!(r10.cursor, 13);
        assert!(r10.entities.games.is_empty());
        let plans = plan_incremental(&r10);
        assert_eq!(plans.len(), 1, "同 media_id LWW：v3 旧版本忽略");
        assert_eq!(plans[0].version, 7);
        assert_eq!(plans[0].intro_secs, Some(90));
        assert_eq!(plans[0].outro_secs, Some(180));
        // 引擎闭环：本地游标置 10（直接 INSERT 绕过 MAX）→ pull_once 增量 → 游标记账 13
        sqlx::query("DELETE FROM sync_state WHERE entity_type = ?")
            .bind(CURSOR_ENTITY)
            .execute(&engine.pool)
            .await
            .expect("reset");
        sqlx::query("INSERT INTO sync_state(entity_type, cursor) VALUES(?, 10)")
            .bind(CURSOR_ENTITY)
            .execute(&engine.pool)
            .await
            .expect("seed cursor");
        engine.pull_once().await.expect("pull_once");
        assert_eq!(read_cursor(&engine.pool).await.expect("read"), (13, false));
        full.assert_async().await;
        inc.assert_async().await;
    }

    #[tokio::test]
    async fn media_sync_pull_once_writes_cursor_on_full_mode() {
        let mut server = mockito::Server::new_async().await;
        let m = server
            .mock("GET", "/api/sync/pull?cursor=0&limit=500")
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(
                r#"{"code":"ok","message":"","traceId":"t_pull","data":{"entities":{"games":[],"favorites":[],"tags":[],"game_tags":[],"emulator_profiles":[]},"cursor":12}}"#,
            )
            .expect(1)
            .create_async()
            .await;
        let client = Arc::new(
            MediaClient::connect(server.url().as_str())
                .await
                .expect("client"),
        );
        let p = pool().await;
        let engine = SyncEngine::new(p, client);
        engine.pull_once().await.expect("pull_once");
        assert_eq!(
            read_cursor(&engine.pool).await.expect("read"),
            (12, false),
            "全量成功 → 写游标 + 清 full_resync"
        );
        m.assert_async().await;
    }

    // ---------- 迁移 0002 冒烟 ----------

    #[tokio::test]
    async fn migration_0002_sync_state_smoke() {
        let p = pool().await;
        // user_version 由 run_migrations 置为迁移清单最大值（0001+0002 → 2）
        let version: i64 = sqlx::query_scalar("PRAGMA user_version")
            .fetch_one(&p)
            .await
            .expect("user_version");
        assert_eq!(version, 2, "0002_sync_state 应已入列");
        // sync_state 可 INSERT/SELECT
        sqlx::query("INSERT INTO sync_state(entity_type, cursor) VALUES('media_mark', 5)")
            .execute(&p)
            .await
            .expect("insert");
        assert_eq!(
            scalar_i64(
                &p,
                "SELECT cursor FROM sync_state WHERE entity_type = 'media_mark'"
            )
            .await,
            5
        );
        // 重复 entity_type INSERT 报 PK 冲突
        let dup =
            sqlx::query("INSERT INTO sync_state(entity_type, cursor) VALUES('media_mark', 6)")
                .execute(&p)
                .await;
        assert!(dup.is_err(), "entity_type PK 冲突应报错");
        // default 列值：last_pull_at NULL / full_resync 0 / updated_at 非空
        let row: Option<(i64, Option<String>)> = sqlx::query_as(
            "SELECT full_resync, last_pull_at FROM sync_state WHERE entity_type = 'media_mark'",
        )
        .fetch_optional(&p)
        .await
        .expect("q");
        let (full_resync, last_pull_at) = row.expect("row");
        assert_eq!(full_resync, 0);
        assert!(last_pull_at.is_none());
    }
}

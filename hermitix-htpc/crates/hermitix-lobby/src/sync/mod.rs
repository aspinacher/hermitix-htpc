//! 同步客户端引擎（T-E3-03/04）：outbox 补传、增量拉取、幂等应用、WS 触发。
//! M2 拍平 + #109 服务端实测契约重写（S1 级缺陷修正，替旧 hermit-sync 线格式）：
//! - push：`POST /api/sync/push` 体 `{device_id, changes, force}`；changes 项
//!   `{entity, entity_id, op, version, payload}`——**实体名单数白名单**
//!   （game/favorite/tag/game_tag/emulator_profile，LobbySyncService.SUPPORTED_ENTITIES），
//!   payload 键 **snake_case**；响应 `{applied, rejected, rejects: Vec<String>}`。
//! - pull：`GET /api/sync/pull?cursor&limit` 响应 `{entities: map, cursor}`；
//!   cursor<=0 **全量快照**（复数桶 games/favorites/tags/game_tags/emulator_profiles + 空
//!   changes，桶行键 camelCase）；cursor>0 **增量**（仅 `changes=[JournalRow]`，camelCase，
//!   `payload` 为 JSON 字符串需二次 parse，键本就 snake_case）。
//! - 游标：`sync_state` 单行 '*' 承载 journal 水位（03 §3.4：只增不回退 + full_resync 全量重拉，
//!   替旧 `app_settings.sync_cursor` 标量）；outbox 重试预算 attempts/last_error（03 §5.1：
//!   退避 1s→5s→30s→5min，attempts 累计 8 次入 dead-letter `pushed=-1`）。
//!
//! B1：HTTP 经 `crate::client::AuthAdapter`（hermitix-net ApiClient），WS 触发经 hermitix-net
//! `SyncWsClient`（首连同步拨号 + 后台托管），禁 reqwest/tungstenite/mdns_sd 直依赖。
pub mod catalog;
pub mod downloader;
pub mod installer;
pub mod push;
use hermitix_net::ws::{SyncWsClient, WsConfig, WsEvent, WsHandle, CMD_CHANNEL_CAP};
use serde::Deserialize;
use sqlx::SqlitePool;
use std::collections::BTreeMap;
use std::sync::mpsc;
use std::sync::{Arc, Mutex};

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
struct PushReq {
    device_id: String,
    changes: Vec<ChangeWire>,
    force: bool,
}

/// push 响应（服务端实证 `PushResult`）：applied/rejected 计数 + rejects 原因串数组。
/// rejects 三种形态：`"unknown entity: X"` / `"missing entity_id for entity: X"` /
/// `"entity/entity_id: 原因"`（第三种可精确定位 outbox 行，前两种按实体名归属）。
#[derive(Debug, Deserialize)]
struct PushResp {
    #[allow(dead_code)] // wire 字段：服务端回报 applied 计数；行级判定以 rejects 串为准
    applied: i64,
    #[allow(dead_code)] // wire 字段：服务端回报 rejected 计数；行级判定以 rejects 串为准
    rejected: i64,
    #[serde(default)]
    rejects: Vec<String>,
}

/// pull 响应（服务端实证 `PullResult`）：entities 双模式映射 + journal 游标水位。
#[derive(Debug, Deserialize)]
struct PullResp {
    entities: BTreeMap<String, serde_json::Value>,
    cursor: i64,
}

/// 增量模式 journal 行（服务端实证 camelCase）：`payload` 为 JSON 字符串（需二次 parse，
/// 键本就 snake_case——journal 落库的是客户端推送时的 payload 原样）。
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
    #[serde(rename = "updatedAt")]
    updated_at: Option<String>,
}

/// outbox 重试预算：attempts 累计达限入 dead-letter（`pushed=-1` 待人工，03 §5.1）。
const DEAD_LETTER_AFTER: i64 = 8;

/// `sync_state` 全局游标行键（#109：sync_state 为 per-entity 表，服务端 pull 游标是 journal
/// id 水位而非 per-entity，故以单行 '*' 承载全局水位 + full_resync 标志）。
const CURSOR_ROW: &str = "*";

enum Cmd {
    SetToken(String),
    ClearToken,
    Trigger,
}

#[derive(Clone)]
pub struct SyncEngine {
    tx: mpsc::Sender<Cmd>,
}

/// 本地写入后投递 outbox（op = upsert | delete）。entity 须为单数白名单名（#109）。
#[allow(clippy::too_many_arguments)]
pub async fn enqueue(
    pool: &SqlitePool,
    entity: &str,
    entity_id: &str,
    op: &str,
    payload_json: Option<&str>,
    version: i64,
    updated_at: &str,
    force: bool,
) -> Result<(), String> {
    sqlx::query("INSERT INTO sync_outbox(entity, entity_id, op, payload, version, updated_at, pushed, force_flag) VALUES(?,?,?,?,?,?,0,?)")
        .bind(entity)
        .bind(entity_id)
        .bind(op)
        .bind(payload_json)
        .bind(version)
        .bind(updated_at)
        .bind(force)
        .execute(pool)
        .await
        .map(|_| ())
        .map_err(|e| format!("outbox insert: {e}"))
}

/// WS 事件 → 同步主循环动作（P1-1 可测接缝，替代原内联 match）：
/// - `Push`：服务端推送 → 触发一轮同步（游标 pull 自愈）；
/// - `CommandDropped`（P1-1）：net 命令通道 drop-oldest 降级观测 → 同样触发一轮
///   同步——被弃最旧帧的服务端最新态由游标 pull 补回（LWW 语义：最新态胜出）；
/// - `Failed`：终态失败 → 上层清句柄、下轮重建；
/// - 其余（Connected/Disconnected/Reconnecting/Pong）：net 内部自愈，忽略。
#[derive(Debug, PartialEq)]
enum WsEventAction {
    Trigger,
    Failed(String),
    Ignore,
}

fn ws_event_action(ev: WsEvent) -> WsEventAction {
    match ev {
        WsEvent::Push(_) | WsEvent::CommandDropped { .. } => WsEventAction::Trigger,
        WsEvent::Failed(msg) => WsEventAction::Failed(msg),
        _ => WsEventAction::Ignore,
    }
}

/// ws 命令通道 gauge 采样节律（P1-7）：主循环 3s/轮 × 10 轮 ≈ 30s 一报，
/// 与 07 §4.1 应用层指标采集频率（30s）对齐——「队列深度 vs 物理占用」
/// 相关性采样要求同节律。**护栏常量**（口径同 P1-1 `CMD_CHANNEL_CAP` /
/// DEAD_LETTER_AFTER：业务阈值才走配置，引擎内运维节律保持私有常量）。
const WS_GAUGE_EVERY_CYCLES: u64 = 10;

/// ws 命令通道 gauge 日志行（P1-7 可测接缝，替代内联采样）：net 可观测原语
/// （`WsHandle::cmd_queue_len` / `dropped_total`）的快照经三判据决定出不出行——
/// - **周期**：每 `WS_GAUGE_EVERY_CYCLES` 轮一次（≈30s），供相关性采样；
/// - **水位**：队列深度过半（`len*2 >= cap`，消费滞后于生产的即时信号），
///   不被周期稀释——尖峰是诊断关键，迟一个周期即丢现场；
/// - **丢帧**：`dropped_total` 较上次采样上升（降级已发生），即时上报并带增量。
///
/// 返回 `None` = 本轮静默（空队 + 无丢帧 + 非周期轮），正常路径零日志刷屏。
/// `last_dropped` 为调用方跨轮持有的上次采样基线（本函数推进它）。
fn ws_queue_gauge_line(
    cycle: u64,
    len: usize,
    cap: usize,
    dropped_total: usize,
    last_dropped: &mut usize,
) -> Option<String> {
    let dropped_delta = dropped_total.saturating_sub(*last_dropped);
    *last_dropped = dropped_total;
    let periodic = cycle > 0 && cycle.is_multiple_of(WS_GAUGE_EVERY_CYCLES);
    // cap=0 退化防护：空 cap 不得让水位判据恒真（有界队列 cap 恒 >0，防御性）
    let backlogged = cap > 0 && len * 2 >= cap;
    if !periodic && !backlogged && dropped_delta == 0 {
        return None;
    }
    Some(format!(
        "[sync] ws cmd queue gauge: len={len}/{cap} dropped=+{dropped_delta} total={dropped_total}{}",
        if periodic { " (periodic)" } else { "" }
    ))
}

impl SyncEngine {
    /// 启动引擎：独立线程内自建连接（pool 必须与使用它的 runtime 同源）+ WS 触发会话。
    /// B1：HTTP 客户端为 `crate::client::AuthAdapter`（经 hermitix-net ApiClient）；
    /// WS 会话为 hermitix-net `SyncWsClient`（首连同步拨号，读帧/心跳/指数退避重连
    /// 由 net 后台会话任务托管），禁 tungstenite/reqwest 直依赖。
    pub fn spawn(db_url: String, base: String) -> Self {
        let (tx, rx) = mpsc::channel::<Cmd>();
        let token: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));

        {
            let token = token.clone();
            let base = base.clone();
            // tx_trig：WS Push 事件自投递 Trigger（tx 本体留待 Self 返回）
            let tx_trig = tx.clone();
            std::thread::spawn(move || {
                // blocking client 只能在此线程创建/持有（其内部 runtime 不得落入 async drop）
                let rt = match tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                {
                    Ok(rt) => rt,
                    Err(_) => return,
                };
                // AuthAdapter 构造为 async（内部持有 net ApiClient/tokens/limiter）
                let client = match rt.block_on(crate::client::AuthAdapter::new(&base)) {
                    Ok(c) => Arc::new(c),
                    Err(e) => {
                        eprintln!("[sync] client init failed: {e}");
                        return;
                    }
                };
                let url = db_url;
                let pool = match rt.block_on(async {
                    let pool = crate::db::connect(&url).await;
                    if let Err(e) = pool {
                        eprintln!("[sync] connect failed: {e}");
                        return None;
                    }
                    let pool = pool.unwrap();
                    // 已有 schema（如调用方先行建表）则跳过迁移，避免并发竞态
                    let has_schema: Option<(i64,)> = sqlx::query_as(
                        "SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'sync_outbox'",
                    )
                    .fetch_optional(&pool)
                    .await
                    .unwrap_or(None);
                    if has_schema.is_none() {
                        if let Err(e) = crate::db::run_migrations(&pool).await {
                            eprintln!("[sync] migrations failed: {e}");
                            return None;
                        }
                    }
                    Some(pool)
                }) {
                    Some(p) => p,
                    None => return,
                };
                // WS 触发会话（B1：经 net SyncWsClient；句柄与事件接收端随主循环存活）
                let mut ws_handle: Option<WsHandle> = None;
                let mut ws_rx: Option<tokio::sync::mpsc::Receiver<WsEvent>> = None;
                // 主循环轮次（outbox 退避窗口折算：1s→5s→30s→5min ≈ 1/2/10/100 轮）
                let mut cycle: u64 = 0;
                // P1-7：累计丢帧采样基线（跨轮持有；接缝每次采样推进它）
                let mut ws_last_dropped: usize = 0;
                loop {
                    let tok = token.lock().unwrap().clone();
                    if let Some(tok) = tok {
                        // token 就绪且无会话时建立（含 Failed 后的下轮重建；recv_timeout 3s 即重建间隔）
                        if ws_rx.is_none() {
                            match rt.block_on(SyncWsClient::connect(
                                WsConfig::new(base.clone()),
                                tok.clone(),
                            )) {
                                Ok((h, rx)) => {
                                    ws_handle = Some(h);
                                    ws_rx = Some(rx);
                                }
                                Err(e) => eprintln!("[sync] ws connect failed: {e}"),
                            }
                        }
                        // push：DB 段 -> HTTP 段 -> DB 段（#109：force 置请求顶层；
                        // 批次内任一 force_flag 行 → 整批 force）
                        let push_part = rt.block_on(async { collect_outbox(&pool, cycle).await });
                        if let Ok((rows, changes, force)) = push_part {
                            if !changes.is_empty() {
                                match rt.block_on(async {
                                    push_http(&client, changes, force, &tok).await
                                }) {
                                    Ok(resp) => {
                                        if let Err(e) = rt.block_on(async {
                                            mark_pushed(&pool, &rows, &resp).await
                                        }) {
                                            eprintln!("[sync] mark error: {e}");
                                        }
                                    }
                                    Err(e) => eprintln!("[sync] push http error: {e}"),
                                }
                            }
                        } else {
                            eprintln!("[sync] collect error: {}", push_part.unwrap_err());
                        }
                        // pull：sync_state 游标（#109：full_resync → 游标 0 走全量快照）
                        let (stored, full_resync) =
                            match rt.block_on(async { read_cursor(&pool).await }) {
                                Ok(v) => v,
                                Err(e) => {
                                    eprintln!("[sync] cursor error: {e}");
                                    (0, false)
                                }
                            };
                        let mut cursor = if full_resync { 0 } else { stored };
                        // pull 分页闭环：响应游标推进则续拉（进展守卫 + 20 页封顶防死循环）；
                        // 服务端增量实测不按 id 过滤（各实体取最新 N 行），无进展即止。
                        let mut pages = 0;
                        loop {
                            pages += 1;
                            if pages > 20 {
                                eprintln!("[sync] pull page cap reached");
                                break;
                            }
                            match rt.block_on(async { pull_http(&client, &tok, cursor).await }) {
                                Ok(resp) => {
                                    // 游标单调（03 §5.2）：响应游标小于本地 → 丢弃响应 +
                                    // full_resync=1 全量重拉 + 告警
                                    if should_full_resync(stored, resp.cursor) {
                                        eprintln!(
                                            "[sync] cursor rollback: resp={} < local={} → full resync",
                                            resp.cursor, stored
                                        );
                                        if let Err(e) =
                                            rt.block_on(async { mark_full_resync(&pool).await })
                                        {
                                            eprintln!("[sync] full_resync mark error: {e}");
                                        }
                                        break;
                                    }
                                    let full_mode = cursor <= 0;
                                    if let Err(e) = rt.block_on(async {
                                        apply_and_save(&pool, &resp, full_mode).await
                                    }) {
                                        eprintln!("[sync] apply error: {e}");
                                        break;
                                    }
                                    if resp.cursor > stored {
                                        if let Err(e) = rt.block_on(async {
                                            write_cursor(&pool, resp.cursor).await
                                        }) {
                                            eprintln!("[sync] cursor save error: {e}");
                                        }
                                    }
                                    if resp.cursor <= cursor {
                                        break; // 无进展：同批最新行反复返回
                                    }
                                    cursor = resp.cursor;
                                }
                                Err(e) => {
                                    eprintln!("[sync] pull http error: {e}");
                                    break;
                                }
                            }
                        }
                    }
                    // token 缺失：释放 WS 会话（防无效 token 后台拨号）
                    if token.lock().unwrap().is_none() {
                        if let Some(h) = ws_handle.take() {
                            h.close();
                        }
                        ws_rx = None;
                    }
                    // WS 事件轮询：Push / CommandDropped（P1-1 命令通道降级观测）→
                    // 自投递 Trigger 走一轮同步（被弃最旧帧由游标 pull 补回）；Failed
                    // （终态：URL 非法/鉴权失败/句柄关闭竞态）→ 记日志清句柄下轮重建；
                    // 通道关闭（会话任务退出）→ 同样重建。
                    // Disconnected/Reconnecting 由 net 内部指数退避自愈，不重建。
                    if let Some(rx) = &mut ws_rx {
                        let mut failed = false;
                        while let Ok(ev) = rx.try_recv() {
                            match ws_event_action(ev) {
                                WsEventAction::Trigger => {
                                    let _ = tx_trig.send(Cmd::Trigger);
                                }
                                WsEventAction::Failed(msg) => {
                                    eprintln!("[sync] ws session failed: {msg}");
                                    failed = true;
                                    break;
                                }
                                WsEventAction::Ignore => {}
                            }
                        }
                        if failed || rx.is_closed() {
                            if let Some(h) = ws_handle.take() {
                                h.close();
                            }
                            ws_rx = None;
                        }
                    }
                    // P1-7 ws 命令通道 gauge 埋点（07 §3.3「判别方法」队列长度项）：
                    // 句柄存活时每轮采样 net 原语，接缝按三判据（周期≈30s / 深度过半 /
                    // 累计丢帧上升）决定出不出行；会话缺席（token 未就绪 / Failed 重建
                    // 间隙）无句柄即无队列可采，静默。
                    if let Some(h) = &ws_handle {
                        if let Some(line) = ws_queue_gauge_line(
                            cycle,
                            h.cmd_queue_len(),
                            CMD_CHANNEL_CAP,
                            h.dropped_total(),
                            &mut ws_last_dropped,
                        ) {
                            eprintln!("{line}");
                        }
                    }
                    match rx.recv_timeout(std::time::Duration::from_secs(3)) {
                        Ok(Cmd::SetToken(t)) => {
                            // token 变更：旧会话先收尾，下轮以新 token 重建
                            if let Some(h) = ws_handle.take() {
                                h.close();
                            }
                            ws_rx = None;
                            *token.lock().unwrap() = Some(t);
                        }
                        Ok(Cmd::ClearToken) => {
                            if let Some(h) = ws_handle.take() {
                                h.close();
                            }
                            ws_rx = None;
                            *token.lock().unwrap() = None;
                        }
                        Ok(Cmd::Trigger) => {}
                        Err(_) => {}
                    }
                    cycle += 1;
                }
            });
        }

        Self { tx }
    }

    pub fn set_token(&self, token: &str) {
        let _ = self.tx.send(Cmd::SetToken(String::from(token)));
    }

    pub fn clear_token(&self) {
        let _ = self.tx.send(Cmd::ClearToken);
    }

    pub fn trigger(&self) {
        let _ = self.tx.send(Cmd::Trigger);
    }
}

fn http_err(e: crate::core::HermitError) -> String {
    format!("sync: {e}")
}

#[derive(Debug)]
struct OutboxRow {
    id: i64,
    entity: String,
    entity_id: String,
}

/// DB 阶段：读取待推送行并构造变更（#109 线格式：单数 entity + entity_id）。
/// 退避窗口（03 §5.1）：attempts>0 的失败行按 attempts 阶退避放行——主循环 3s/轮，
/// 折算窗口 attempts=1 → 2 轮（5s）、=2 → 10 轮（30s）、≥3 → 100 轮（5min）。
#[allow(clippy::type_complexity)]
async fn collect_outbox(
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
fn backoff_cycles(attempts: i64) -> u64 {
    match attempts {
        0 => 1,
        1 => 2,   // ≥5s
        2 => 10,  // ≥30s
        _ => 100, // ≥5min（attempts≥3）
    }
}

/// HTTP 阶段（async）：经 AuthAdapter 门面推送（#109：force 置请求顶层）。
async fn push_http(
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
async fn mark_pushed(pool: &SqlitePool, rows: &[OutboxRow], resp: &PushResp) -> Result<(), String> {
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
fn reject_reason_for<'a>(row: &OutboxRow, rejects: &'a [String]) -> Option<&'a String> {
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
async fn mark_attempt(pool: &SqlitePool, id: i64, err: &str) -> Result<(), String> {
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
async fn read_cursor(pool: &SqlitePool) -> Result<(i64, bool), String> {
    let row: Option<(i64, i64)> =
        sqlx::query_as("SELECT cursor, full_resync FROM sync_state WHERE entity = ?")
            .bind(CURSOR_ROW)
            .fetch_optional(pool)
            .await
            .map_err(|e| format!("cursor read: {e}"))?;
    Ok(row.map(|(c, f)| (c, f != 0)).unwrap_or((0, false)))
}

/// DB 阶段：写游标（只增不回退：SQL MAX 兜底）；写入即视为全量重拉完成，清 full_resync。
async fn write_cursor(pool: &SqlitePool, cursor: i64) -> Result<(), String> {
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
fn should_full_resync(stored: i64, resp_cursor: i64) -> bool {
    stored > 0 && resp_cursor < stored
}

/// DB 阶段：标记全量重拉（游标不清零——只增不回退；full_resync=1 使下一轮 pull 以
/// cursor=0 拉快照，03 §5.2）。
async fn mark_full_resync(pool: &SqlitePool) -> Result<(), String> {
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
async fn pull_http(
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
async fn apply_and_save(pool: &SqlitePool, resp: &PullResp, full_mode: bool) -> Result<(), String> {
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
async fn apply_change(pool: &SqlitePool, c: &ChangeWire) {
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

async fn upsert_game(pool: &SqlitePool, c: &ChangeWire) -> Result<(), String> {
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
async fn upsert_simple(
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

async fn delete_simple(pool: &SqlitePool, table: &str, c: &ChangeWire) -> Result<(), String> {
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

/// 本机平台标识（与服务端模板/档案列同口径：windows|linux|macos；x86_64→x64，aarch64→arm64）。
pub fn local_platform() -> (String, String) {
    (
        String::from(std::env::consts::OS),
        arch_alias(std::env::consts::ARCH),
    )
}

fn arch_alias(a: &str) -> String {
    match a {
        "x86_64" | "amd64" => String::from("x64"),
        "aarch64" => String::from("arm64"),
        other => String::from(other),
    }
}

/// 档案是否属于本机平台（P7：不同设备模拟器不同，按平台过滤应用；payload 缺字段按匹配处理）。
pub fn profile_matches_local_platform(os: Option<&str>, arch: Option<&str>) -> bool {
    let (local_os, local_arch) = local_platform();
    let os_ok = os
        .map(|o| o.eq_ignore_ascii_case(&local_os))
        .unwrap_or(true);
    let arch_ok = arch
        .map(|a| a.eq_ignore_ascii_case(&local_arch))
        .unwrap_or(true);
    os_ok && arch_ok
}

/// 从 payload 取 (game_id, tag_id)，缺失时退回解析复合 id "gameId:tagId"（快照 id 口径）。
fn tag_pair(c: &ChangeWire) -> Option<(String, String)> {
    if let Some(p) = &c.payload {
        let g = p.get("game_id").and_then(|v| v.as_str());
        let t = p.get("tag_id").and_then(|v| v.as_str());
        if let (Some(g), Some(t)) = (g, t) {
            if !g.is_empty() && !t.is_empty() {
                return Some((String::from(g), String::from(t)));
            }
        }
    }
    c.entity_id
        .split_once(':')
        .map(|(a, b)| (String::from(a), String::from(b)))
}

/// game_tags 关联（P5）：以 payload 为准落库（键为复合，客户端表无版本列，幂等插入）。
async fn apply_game_tag(pool: &SqlitePool, c: &ChangeWire) -> Result<(), String> {
    let Some((gid, tid)) = tag_pair(c) else {
        return Ok(());
    };
    sqlx::query("INSERT OR IGNORE INTO game_tags(game_id, tag_id) VALUES(?, ?)")
        .bind(&gid)
        .bind(&tid)
        .execute(pool)
        .await
        .map(|_| ())
        .map_err(|e| format!("apply game_tags: {e}"))
}

async fn delete_game_tag(pool: &SqlitePool, c: &ChangeWire) -> Result<(), String> {
    let Some((gid, tid)) = tag_pair(c) else {
        return Ok(());
    };
    sqlx::query("DELETE FROM game_tags WHERE game_id = ? AND tag_id = ?")
        .bind(&gid)
        .bind(&tid)
        .execute(pool)
        .await
        .map(|_| ())
        .map_err(|e| format!("delete game_tags: {e}"))
}

/// 模拟器档案（P7）：按本机 os/arch 过滤应用——异平台档案不入本机库。
async fn apply_emulator_profile(pool: &SqlitePool, c: &ChangeWire) -> Result<(), String> {
    let Some(p) = &c.payload else { return Ok(()) };
    let os = p.get("os").and_then(|v| v.as_str());
    let arch = p.get("arch").and_then(|v| v.as_str());
    if !profile_matches_local_platform(os, arch) {
        return Ok(()); // 异平台档案静默跳过
    }
    let (local_os, _) = local_platform();
    let os_val = match os {
        Some(o) => String::from(o),
        None => local_os,
    };
    let id = p
        .get("id")
        .and_then(|v| v.as_str())
        .unwrap_or(c.entity_id.as_str());
    let name = p.get("name").and_then(|v| v.as_str()).unwrap_or("");
    let system = p.get("system_name").and_then(|v| v.as_str()).unwrap_or("");
    let exe = p.get("executable_path").and_then(|v| v.as_str());
    let args = p
        .get("args_template")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let exts = p
        .get("rom_extensions")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let mode = p
        .get("launch_mode")
        .and_then(|v| v.as_str())
        .unwrap_or("direct");
    let updated = c.updated_at.clone().unwrap_or_default();
    sqlx::query(
        "INSERT INTO emulator_profiles(id, name, system_name, os, scope, executable_path, args_template, rom_extensions, launch_mode, is_template, created_at, updated_at, version, deleted) VALUES(?, ?, ?, ?, 'synced', ?, ?, ?, ?, 0, ?, ?, ?, 0) ON CONFLICT(id) DO UPDATE SET name=excluded.name, system_name=excluded.system_name, os=excluded.os, executable_path=excluded.executable_path, args_template=excluded.args_template, rom_extensions=excluded.rom_extensions, launch_mode=excluded.launch_mode, updated_at=excluded.updated_at, version=excluded.version, deleted=0 WHERE excluded.version > emulator_profiles.version",
    )
    .bind(id)
    .bind(name)
    .bind(system)
    .bind(&os_val)
    .bind(exe)
    .bind(args)
    .bind(exts)
    .bind(mode)
    .bind(&updated)
    .bind(&updated)
    .bind(c.version)
    .execute(pool)
    .await
    .map(|_| ())
    .map_err(|e| format!("apply emulator_profiles: {e}"))
}

/// 档案删除：硬删（本地列表按 is_template=0 过滤，软删行仍会出现在列表）。
async fn delete_emulator_profile_sync(pool: &SqlitePool, c: &ChangeWire) -> Result<(), String> {
    sqlx::query("DELETE FROM core_mappings WHERE profile_id = ?")
        .bind(&c.entity_id)
        .execute(pool)
        .await
        .map(|_| ())
        .map_err(|e| format!("delete profile mappings: {e}"))?;
    sqlx::query("DELETE FROM emulator_profiles WHERE id = ?")
        .bind(&c.entity_id)
        .execute(pool)
        .await
        .map(|_| ())
        .map_err(|e| format!("delete emulator_profiles: {e}"))
}

/// 请求全量重同步（#109：sync_state.full_resync=1，下一轮 pull 以 cursor=0 拉快照；
/// 游标不清零——只增不回退）。
pub async fn request_resync(pool: &SqlitePool) -> Result<(), String> {
    mark_full_resync(pool).await
}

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

/// 全量快照复数桶键 → 单数实体名（服务端 SUPPORTED_ENTITIES 白名单口径，#109）。
fn singular_of(bucket: &str) -> Option<&'static str> {
    match bucket {
        "games" => Some("game"),
        "favorites" => Some("favorite"),
        "tags" => Some("tag"),
        "game_tags" => Some("game_tag"),
        "emulator_profiles" => Some("emulator_profile"),
        _ => None,
    }
}

#[cfg(test)]
mod tests;

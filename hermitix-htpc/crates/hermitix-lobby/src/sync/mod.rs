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
mod tests {
    use super::*;

    /// P1-1 接缝回归：Push / CommandDropped → Trigger（补 pull 兜底）；Failed →
    /// Failed（重建）；其余自愈类 → Ignore。
    #[test]
    fn ws_event_action_maps_dropped_to_trigger() {
        use hermitix_net::ws::WsPush;
        let push = WsEvent::Push(WsPush::new(
            "game",
            "1",
            "upsert",
            serde_json::json!({"k": 1}),
        ));
        assert_eq!(
            ws_event_action(push),
            WsEventAction::Trigger,
            "服务端推送应触发同步轮"
        );
        assert_eq!(
            ws_event_action(WsEvent::CommandDropped { dropped: 3 }),
            WsEventAction::Trigger,
            "命令通道降级观测应触发同步轮补回被弃帧"
        );
        assert_eq!(
            ws_event_action(WsEvent::Failed("boom".into())),
            WsEventAction::Failed("boom".into()),
            "终态失败应重建会话"
        );
        for ev in [
            WsEvent::Connected,
            WsEvent::Disconnected,
            WsEvent::Reconnecting { attempt: 2 },
            WsEvent::Pong,
        ] {
            assert_eq!(
                ws_event_action(ev),
                WsEventAction::Ignore,
                "自愈类事件应被忽略"
            );
        }
    }

    /// P1-7 接缝回归：周期 / 水位 / 丢帧三判据 + 静默路径 + cap 退化防护；
    /// 丢帧增量为相对上次采样的差（同累计二次采样不得重复刷屏）。
    #[test]
    fn ws_queue_gauge_line_periodic_backlog_and_drops() {
        let cap = CMD_CHANNEL_CAP;
        let mut last = 0usize;
        assert!(
            ws_queue_gauge_line(3, 0, cap, 0, &mut last).is_none(),
            "非周期轮 + 空队 + 无丢帧应静默"
        );
        // 周期判据：每 10 轮一次，行含深度 / 增量 / 周期标记
        let line = ws_queue_gauge_line(10, 4, cap, 0, &mut last).expect("第 10 轮应出周期 gauge");
        assert!(line.contains(&format!("len=4/{cap}")), "行应含深度：{line}");
        assert!(line.contains("dropped=+0"), "行应含丢帧增量：{line}");
        assert!(line.contains("(periodic)"), "周期行应带标记：{line}");
        assert_eq!(last, 0, "零丢帧采样后基线不变");
        // 水位判据：深度过半即时报（非周期轮、无丢帧），不带周期标记
        let line = ws_queue_gauge_line(11, cap / 2, cap, 0, &mut last).expect("半满应即时上报");
        assert!(
            line.contains(&format!("len={}/{cap}", cap / 2)),
            "半满行应含深度：{line}"
        );
        assert!(
            !line.contains("(periodic)"),
            "非周期行不得带周期标记：{line}"
        );
        // 水位边界：不过半静默
        assert!(
            ws_queue_gauge_line(12, cap / 2 - 1, cap, 0, &mut last).is_none(),
            "未过半不得触发水位判据"
        );
        // 丢帧判据：累计上升即时报，增量为相对上次采样差；同累计二次采样静默
        let line = ws_queue_gauge_line(13, 0, cap, 7, &mut last).expect("丢帧上升应即时上报");
        assert!(line.contains("dropped=+7"), "增量应相对上次基线：{line}");
        assert!(line.contains("total=7"), "行应含累计基线：{line}");
        assert_eq!(last, 7, "采样后基线推进到 7");
        assert!(
            ws_queue_gauge_line(14, 0, cap, 7, &mut last).is_none(),
            "同累计二次采样应静默（防重复刷屏）"
        );
        // cap=0 退化防护：空 cap 不得让水位判据恒真
        assert!(
            ws_queue_gauge_line(1, 0, 0, 0, &mut last).is_none(),
            "cap=0 不得退化为恒报"
        );
    }

    /// 内存库 + 全量迁移（0001~0007，含 sync_state / attempts / last_error 列）。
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

    async fn scalar_str(pool: &SqlitePool, sql: &str) -> Option<String> {
        let row: Option<(String,)> = sqlx::query_as(sql)
            .fetch_optional(pool)
            .await
            .expect("query");
        row.map(|(s,)| s)
    }

    /// 入队一行并回读 id（attempts 可事后设定，模拟失败累积轮次）。
    async fn enqueue_row(pool: &SqlitePool, entity: &str, eid: &str, attempts: i64) -> i64 {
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

    async fn row_state(pool: &SqlitePool, id: i64) -> (i64, i64, Option<String>) {
        let row: Option<(i64, i64, Option<String>)> =
            sqlx::query_as("SELECT pushed, attempts, last_error FROM sync_outbox WHERE id = ?")
                .bind(id)
                .fetch_optional(pool)
                .await
                .expect("read state");
        row.expect("row exists")
    }

    fn outbox_row(id: i64, entity: &str, eid: &str) -> OutboxRow {
        OutboxRow {
            id,
            entity: String::from(entity),
            entity_id: String::from(eid),
        }
    }

    fn wire(entity: &str, eid: &str, op: &str, version: i64) -> ChangeWire {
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

    #[test]
    fn change_wire_serializes_singular_snake() {
        let c = ChangeWire {
            entity: String::from("game"),
            entity_id: String::from("g1"),
            op: String::from("upsert"),
            payload: Some(serde_json::json!({"normalized_title": "t", "cover_url": "u"})),
            version: 3,
            updated_at: None,
        };
        let v = serde_json::to_value(&c).expect("ser");
        let obj = v.as_object().expect("obj");
        // push 线不带 updated_at、不出现旧 hermit-sync 的 id 字段、无 camelCase
        assert!(!obj.contains_key("updated_at"));
        assert!(!obj.contains_key("id"));
        assert!(!obj.contains_key("entityId"));
        assert_eq!(obj.get("entity").and_then(|x| x.as_str()), Some("game"));
        assert_eq!(obj.get("entity_id").and_then(|x| x.as_str()), Some("g1"));
        assert_eq!(obj.get("op").and_then(|x| x.as_str()), Some("upsert"));
        assert_eq!(obj.get("version").and_then(|x| x.as_i64()), Some(3));
        let payload = obj
            .get("payload")
            .and_then(|x| x.as_object())
            .expect("payload");
        assert!(payload.contains_key("normalized_title"));
        assert!(payload.contains_key("cover_url"));
    }

    #[test]
    fn change_wire_deserializes_push_line() {
        let json = r#"{"entity":"game_tag","entity_id":"g1:t1","op":"upsert","payload":{"game_id":"g1","tag_id":"t1"},"version":1}"#;
        let c: ChangeWire = serde_json::from_str(json).expect("de");
        assert_eq!(c.entity, "game_tag");
        assert_eq!(c.entity_id, "g1:t1");
        assert!(c.updated_at.is_none());
        assert_eq!(
            c.payload
                .as_ref()
                .and_then(|p| p.get("game_id"))
                .and_then(|v| v.as_str()),
            Some("g1")
        );
    }

    #[test]
    fn push_req_serializes_top_level_force() {
        let req = PushReq {
            device_id: String::from("desktop"),
            changes: vec![wire("game", "g1", "upsert", 1)],
            force: true,
        };
        let v = serde_json::to_value(&req).expect("ser");
        assert_eq!(v.get("device_id").and_then(|x| x.as_str()), Some("desktop"));
        assert_eq!(v.get("force").and_then(|x| x.as_bool()), Some(true));
        let changes = v
            .get("changes")
            .and_then(|x| x.as_array())
            .expect("changes");
        assert_eq!(changes.len(), 1);
        assert_eq!(
            changes[0].get("entity").and_then(|x| x.as_str()),
            Some("game")
        );
        assert_eq!(
            changes[0].get("entity_id").and_then(|x| x.as_str()),
            Some("g1")
        );
    }

    #[test]
    fn push_resp_parses_rejects_string_array() {
        let json = r#"{"applied":2,"rejected":1,"rejects":["game/g1: version conflict","unknown entity: games"]}"#;
        let r: PushResp = serde_json::from_str(json).expect("de");
        assert_eq!(r.applied, 2);
        assert_eq!(r.rejected, 1);
        assert_eq!(r.rejects.len(), 2);
        assert_eq!(r.rejects[0], "game/g1: version conflict");
        // rejects 缺省 = 空数组（无 reject 的正常批次）
        let r2: PushResp = serde_json::from_str(r#"{"applied":1,"rejected":0}"#).expect("de2");
        assert!(r2.rejects.is_empty());
    }

    #[test]
    fn pull_resp_parses_entities_cursor_modes() {
        let full = r#"{"entities":{"games":[{"id":"g1"}],"favorites":[],"tags":[]},"cursor":42}"#;
        let r: PullResp = serde_json::from_str(full).expect("de full");
        assert_eq!(r.cursor, 42);
        assert!(r.entities.contains_key("games"));
        assert!(!r.entities.contains_key("changes"));
        let inc = r#"{"entities":{"changes":[{"id":7,"userId":1,"entity":"game","entityId":"g1","op":"upsert","version":2,"payload":"{\"id\":\"g1\"}","updatedAt":"9"}]},"cursor":43}"#;
        let r2: PullResp = serde_json::from_str(inc).expect("de inc");
        assert_eq!(r2.cursor, 43);
        let rows: Vec<JournalRow> =
            serde_json::from_value(r2.entities.get("changes").unwrap().clone()).expect("journal");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].entity, "game");
        assert_eq!(rows[0].entity_id, "g1");
        assert_eq!(rows[0].version, 2);
        assert_eq!(rows[0].updated_at.as_deref(), Some("9"));
    }

    #[test]
    fn backoff_cycles_matches_03_5_1_ladder() {
        assert_eq!(backoff_cycles(0), 1);
        assert_eq!(backoff_cycles(1), 2); // ≥5s
        assert_eq!(backoff_cycles(2), 10); // ≥30s
        assert_eq!(backoff_cycles(3), 100); // ≥5min
        assert_eq!(backoff_cycles(8), 100);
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
        assert_eq!(singular_of("unknown_bucket"), None);
    }

    #[test]
    fn tag_pair_payload_wins_over_composite_id() {
        let with_payload = ChangeWire {
            entity: String::from("game_tag"),
            entity_id: String::from("g1:t1"),
            op: String::from("upsert"),
            payload: Some(serde_json::json!({"game_id": "gA", "tag_id": "tA"})),
            version: 1,
            updated_at: None,
        };
        assert_eq!(
            tag_pair(&with_payload),
            Some((String::from("gA"), String::from("tA")))
        );
        assert_eq!(
            tag_pair(&wire("game_tag", "g1:t1", "upsert", 1)),
            Some((String::from("g1"), String::from("t1")))
        );
        assert_eq!(tag_pair(&wire("game_tag", "no-sep", "upsert", 1)), None);
    }

    #[test]
    fn profile_platform_filter_missing_fields_match() {
        assert!(profile_matches_local_platform(None, None));
        let (os, arch) = local_platform();
        assert!(profile_matches_local_platform(Some(&os), Some(&arch)));
        let foreign = if os == "windows" { "linux" } else { "windows" };
        assert!(!profile_matches_local_platform(Some(foreign), Some("x64")));
    }

    // ---------- collect_outbox：attempts 阶退避放行 + force 批次 ----------

    #[tokio::test]
    async fn collect_outbox_backoff_windows() {
        let p = pool().await;
        let fresh = enqueue_row(&p, "game", "g0", 0).await;
        let a1 = enqueue_row(&p, "game", "g1", 1).await;
        let a2 = enqueue_row(&p, "game", "g2", 2).await;
        let a3 = enqueue_row(&p, "game", "g3", 3).await;
        let ids = |rows: &[OutboxRow]| -> Vec<i64> { rows.iter().map(|r| r.id).collect() };
        let (rows, changes, force) = collect_outbox(&p, 1).await.expect("collect");
        assert_eq!(ids(&rows), vec![fresh]); // attempts>0 全在退避窗口内
        assert_eq!(changes.len(), 1);
        assert_eq!(changes[0].entity, "game"); // 单数白名单
        assert_eq!(changes[0].entity_id, "g0");
        assert!(!force);
        assert!(changes[0].updated_at.is_none()); // push 线不带
        let (rows, _, _) = collect_outbox(&p, 2).await.expect("collect");
        assert_eq!(ids(&rows), vec![fresh, a1]);
        let (rows, _, _) = collect_outbox(&p, 10).await.expect("collect");
        assert_eq!(ids(&rows), vec![fresh, a1, a2]);
        let (rows, _, _) = collect_outbox(&p, 100).await.expect("collect");
        assert_eq!(ids(&rows), vec![fresh, a1, a2, a3]);
        let (rows, _, _) = collect_outbox(&p, 200).await.expect("collect");
        assert_eq!(ids(&rows), vec![fresh, a1, a2, a3]); // 200%2==0 且 %10==0 且 %100==0
    }

    #[tokio::test]
    async fn collect_outbox_force_flag_batches() {
        let p = pool().await;
        enqueue(&p, "game", "g1", "upsert", Some("{\"k\":1}"), 1, "0", true)
            .await
            .expect("enqueue");
        enqueue(&p, "tag", "t1", "upsert", None, 1, "0", false)
            .await
            .expect("enqueue");
        let (rows, changes, force) = collect_outbox(&p, 0).await.expect("collect");
        assert!(force, "批次内任一 force_flag 行 → 整批 force");
        assert_eq!(rows.len(), 2);
        assert_eq!(changes.iter().filter(|c| c.payload.is_none()).count(), 1);
    }

    // ---------- mark_pushed：rejects 三分支 + dead-letter ----------

    #[tokio::test]
    async fn reject_reason_for_precise_prefix_requires_colon() {
        let r = outbox_row(1, "game", "g1");
        let rejects = vec![String::from("game/g10: conflict")];
        assert!(
            reject_reason_for(&r, &rejects).is_none(),
            "前缀相同但 id 不同不得误命中"
        );
        let rejects = vec![String::from("game/g1: conflict")];
        assert_eq!(
            reject_reason_for(&r, &rejects).map(String::as_str),
            Some("game/g1: conflict")
        );
    }

    #[tokio::test]
    async fn reject_reason_for_idless_forms() {
        let unknown_row = outbox_row(1, "games", "g1");
        assert_eq!(
            reject_reason_for(&unknown_row, &[String::from("unknown entity: games")])
                .map(String::as_str),
            Some("unknown entity: games")
        );
        assert!(reject_reason_for(
            &outbox_row(2, "game", "g1"),
            &[String::from("unknown entity: games")]
        )
        .is_none());
        let empty = outbox_row(3, "game", "");
        assert_eq!(
            reject_reason_for(
                &empty,
                &[String::from("missing entity_id for entity: game")]
            )
            .map(String::as_str),
            Some("missing entity_id for entity: game")
        );
        assert!(reject_reason_for(
            &outbox_row(4, "game", "g1"),
            &[String::from("missing entity_id for entity: game")]
        )
        .is_none());
    }

    #[tokio::test]
    async fn mark_pushed_precise_reject_marks_attempt_others_pushed() {
        let p = pool().await;
        let g1 = enqueue_row(&p, "game", "g1", 0).await;
        let g2 = enqueue_row(&p, "game", "g2", 0).await;
        let rows = vec![outbox_row(g1, "game", "g1"), outbox_row(g2, "game", "g2")];
        let resp = PushResp {
            applied: 1,
            rejected: 1,
            rejects: vec![String::from("game/g1: version conflict")],
        };
        mark_pushed(&p, &rows, &resp).await.expect("mark");
        let (pushed, attempts, err) = row_state(&p, g1).await;
        assert_eq!(pushed, 0);
        assert_eq!(attempts, 1);
        assert_eq!(err.as_deref(), Some("game/g1: version conflict"));
        let (pushed, _, _) = row_state(&p, g2).await;
        assert_eq!(pushed, 1, "未命中 rejects 的行视为已应用（幂等重发无害）");
    }

    #[tokio::test]
    async fn mark_pushed_unknown_entity_matches_by_entity_name() {
        let p = pool().await;
        let legacy = enqueue_row(&p, "games", "g9", 0).await; // 迁移前遗留复数行
        let ok = enqueue_row(&p, "game", "g1", 0).await;
        let rows = vec![
            outbox_row(legacy, "games", "g9"),
            outbox_row(ok, "game", "g1"),
        ];
        let resp = PushResp {
            applied: 1,
            rejected: 1,
            rejects: vec![String::from("unknown entity: games")],
        };
        mark_pushed(&p, &rows, &resp).await.expect("mark");
        let (pushed, attempts, _) = row_state(&p, legacy).await;
        assert_eq!(
            (pushed, attempts),
            (0, 1),
            "复数遗留行按实体名归属，不命中则永卡批次"
        );
        let (pushed, _, _) = row_state(&p, ok).await;
        assert_eq!(pushed, 1);
    }

    #[tokio::test]
    async fn mark_pushed_empty_rejects_marks_all_pushed() {
        let p = pool().await;
        let id = enqueue_row(&p, "game", "g1", 0).await;
        let resp = PushResp {
            applied: 1,
            rejected: 0,
            rejects: Vec::new(),
        };
        mark_pushed(&p, &[outbox_row(id, "game", "g1")], &resp)
            .await
            .expect("mark");
        assert_eq!(row_state(&p, id).await.0, 1);
    }

    #[tokio::test]
    async fn mark_attempt_dead_letters_after_eight() {
        let p = pool().await;
        let id = enqueue_row(&p, "game", "g1", 0).await;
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

    // ---------- 游标：只增不回退 + full_resync ----------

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
        request_resync(&p).await.expect("resync");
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

    // ---------- apply：全量快照（camel→snake 桶归一 + 平台过滤 + 墓碑） ----------

    async fn apply_json(pool: &SqlitePool, json: &str, full: bool) {
        let resp: PullResp = serde_json::from_str(json).expect("pull resp");
        apply_and_save(pool, &resp, full).await.expect("apply");
    }

    #[tokio::test]
    async fn apply_full_snapshot_camel_to_snake_all_buckets() {
        let p = pool().await;
        let (os, arch) = local_platform();
        let json = serde_json::json!({
            "entities": {
                "games": [{ "id": "g1", "title": "T", "normalizedTitle": "t", "releaseDate": "2020-01-01", "coverUrl": "http://c", "updatedAt": "9", "version": 2 }],
                "favorites": [{ "id": "f1", "gameId": "g1", "version": 1 }],
                "tags": [{ "id": "t1", "name": "RPG", "color": "#f00", "version": 1 }],
                "game_tags": [{ "gameId": "g1", "tagId": "t1" }],
                "emulator_profiles": [{ "id": "p1", "name": "P", "systemName": "NES", "os": os, "arch": arch, "executablePath": "emu.exe", "argsTemplate": "{rom}", "romExtensions": ".nes", "launchMode": "direct", "version": 1, "updatedAt": "9" }],
                "unknown_bucket": [{ "id": "x" }]
            },
            "cursor": 42
        })
        .to_string();
        apply_json(&p, &json, true).await;
        assert_eq!(
            scalar_str(&p, "SELECT title FROM games WHERE id = 'g1'")
                .await
                .as_deref(),
            Some("T")
        );
        assert_eq!(
            scalar_str(&p, "SELECT normalized_title FROM games WHERE id = 'g1'")
                .await
                .as_deref(),
            Some("t")
        );
        assert_eq!(
            scalar_str(&p, "SELECT release_date FROM games WHERE id = 'g1'")
                .await
                .as_deref(),
            Some("2020-01-01")
        );
        assert_eq!(
            scalar_str(&p, "SELECT cover_url FROM games WHERE id = 'g1'")
                .await
                .as_deref(),
            Some("http://c")
        );
        assert_eq!(
            scalar_i64(&p, "SELECT version FROM games WHERE id = 'g1'").await,
            2
        );
        assert_eq!(scalar_i64(&p, "SELECT COUNT(*) FROM favorites").await, 1);
        assert_eq!(
            scalar_str(&p, "SELECT game_id FROM favorites WHERE id = 'f1'")
                .await
                .as_deref(),
            Some("g1")
        );
        assert_eq!(scalar_i64(&p, "SELECT COUNT(*) FROM tags").await, 1);
        assert_eq!(
            scalar_str(&p, "SELECT color FROM tags WHERE id = 't1'")
                .await
                .as_deref(),
            Some("#f00")
        );
        assert_eq!(
            scalar_i64(
                &p,
                "SELECT COUNT(*) FROM game_tags WHERE game_id = 'g1' AND tag_id = 't1'"
            )
            .await,
            1
        );
        assert_eq!(
            scalar_i64(&p, "SELECT COUNT(*) FROM emulator_profiles").await,
            1
        );
        assert_eq!(
            scalar_str(
                &p,
                "SELECT system_name FROM emulator_profiles WHERE id = 'p1'"
            )
            .await
            .as_deref(),
            Some("NES")
        );
        assert_eq!(
            scalar_str(&p, "SELECT scope FROM emulator_profiles WHERE id = 'p1'")
                .await
                .as_deref(),
            Some("synced")
        );
    }

    #[tokio::test]
    async fn apply_full_snapshot_platform_filter_and_tombstone() {
        let p = pool().await;
        let (os, arch) = local_platform();
        let foreign_os = if os == "windows" { "linux" } else { "windows" };
        let json = serde_json::json!({
            "entities": {
                "emulator_profiles": [
                    { "id": "p1", "name": "Local", "systemName": "NES", "os": os, "arch": arch, "executablePath": "a", "argsTemplate": "", "romExtensions": ".nes", "launchMode": "direct", "version": 1, "updatedAt": "9" },
                    { "id": "p2", "name": "Foreign", "systemName": "SNES", "os": foreign_os, "arch": "x64", "executablePath": "b", "argsTemplate": "", "romExtensions": ".sfc", "launchMode": "direct", "version": 1, "updatedAt": "9" },
                    { "id": "p3", "name": "AnyOs", "systemName": "GB", "executablePath": "c", "argsTemplate": "", "romExtensions": ".gb", "launchMode": "direct", "version": 1, "updatedAt": "9" }
                ]
            },
            "cursor": 5
        })
        .to_string();
        apply_json(&p, &json, true).await;
        assert_eq!(
            scalar_i64(&p, "SELECT COUNT(*) FROM emulator_profiles").await,
            2,
            "异平台档案静默跳过，缺 os/arch 按匹配处理"
        );
        assert_eq!(
            scalar_i64(&p, "SELECT COUNT(*) FROM emulator_profiles WHERE id = 'p2'").await,
            0
        );

        // 桶行 deleted 标志 → op=delete（墓碑软删，LWW 版本推进）
        let up = serde_json::json!({
            "entities": { "games": [{ "id": "g1", "title": "T", "normalizedTitle": "t", "version": 2, "updatedAt": "9" }] },
            "cursor": 6
        })
        .to_string();
        apply_json(&p, &up, true).await;
        let del = serde_json::json!({
            "entities": { "games": [{ "id": "g1", "title": "T", "normalizedTitle": "t", "deleted": true, "version": 5, "updatedAt": "10" }] },
            "cursor": 7
        })
        .to_string();
        apply_json(&p, &del, true).await;
        assert_eq!(
            scalar_i64(&p, "SELECT deleted FROM games WHERE id = 'g1'").await,
            1
        );
        assert_eq!(
            scalar_i64(&p, "SELECT version FROM games WHERE id = 'g1'").await,
            5
        );
    }

    // ---------- apply：增量 journal（payload 为 JSON 字符串 + 二次 parse） ----------

    #[tokio::test]
    async fn apply_incremental_changes_payload_string_and_delete() {
        let p = pool().await;
        let json = r#"{"entities":{"changes":[
            {"id":1,"userId":7,"entity":"game","entityId":"g1","op":"upsert","version":4,"payload":"{\"id\":\"g1\",\"title\":\"X\",\"normalized_title\":\"x\",\"updated_at\":\"9\"}","updatedAt":"9"},
            {"id":2,"userId":7,"entity":"tag","entityId":"t1","op":"upsert","version":1,"payload":"{\"id\":\"t1\",\"name\":\"RPG\"}","updatedAt":"9"},
            {"id":3,"userId":7,"entity":"game_tag","entityId":"g1:t1","op":"upsert","version":1,"payload":"{\"game_id\":\"g1\",\"tag_id\":\"t1\"}","updatedAt":"9"}
        ]},"cursor":8}"#;
        apply_json(&p, json, false).await;
        assert_eq!(
            scalar_str(&p, "SELECT title FROM games WHERE id = 'g1'")
                .await
                .as_deref(),
            Some("X")
        );
        assert_eq!(
            scalar_i64(&p, "SELECT version FROM games WHERE id = 'g1'").await,
            4
        );
        assert_eq!(
            scalar_str(&p, "SELECT updated_at FROM games WHERE id = 'g1'")
                .await
                .as_deref(),
            Some("9")
        );
        assert_eq!(
            scalar_i64(&p, "SELECT COUNT(*) FROM tags WHERE id = 't1'").await,
            1
        );
        assert_eq!(
            scalar_i64(
                &p,
                "SELECT COUNT(*) FROM game_tags WHERE game_id = 'g1' AND tag_id = 't1'"
            )
            .await,
            1
        );
        // 增量删除：op=delete → 墓碑（LWW 版本推进）
        let del = r#"{"entities":{"changes":[
            {"id":4,"userId":7,"entity":"tag","entityId":"t1","op":"delete","version":5,"payload":null,"updatedAt":"10"}
        ]},"cursor":9}"#;
        apply_json(&p, del, false).await;
        assert_eq!(
            scalar_i64(&p, "SELECT deleted FROM tags WHERE id = 't1'").await,
            1
        );
        assert_eq!(
            scalar_i64(&p, "SELECT version FROM tags WHERE id = 't1'").await,
            5
        );
    }

    #[tokio::test]
    async fn apply_incremental_lww_ignores_older_version() {
        let p = pool().await;
        let up5 = r#"{"entities":{"changes":[
            {"id":1,"userId":7,"entity":"game","entityId":"g1","op":"upsert","version":5,"payload":"{\"id\":\"g1\",\"title\":\"NEW\"}","updatedAt":"9"}
        ]},"cursor":2}"#;
        apply_json(&p, up5, false).await;
        let up3 = r#"{"entities":{"changes":[
            {"id":2,"userId":7,"entity":"game","entityId":"g1","op":"upsert","version":3,"payload":"{\"id\":\"g1\",\"title\":\"OLD\"}","updatedAt":"8"}
        ]},"cursor":3}"#;
        apply_json(&p, up3, false).await;
        assert_eq!(
            scalar_str(&p, "SELECT title FROM games WHERE id = 'g1'")
                .await
                .as_deref(),
            Some("NEW")
        );
        assert_eq!(
            scalar_i64(&p, "SELECT version FROM games WHERE id = 'g1'").await,
            5
        );
    }

    // ---------- push 封装：本地写入 + outbox 入队（单数实体 + snake 键） ----------

    #[tokio::test]
    async fn push_game_profile_enqueues_singular_snake() {
        let p = pool().await;
        push::push_game_profile(
            &p,
            "g1",
            "My Game",
            Some("sum"),
            Some("2024-01-01"),
            Some("http://c"),
            Some(4.5),
        )
        .await
        .expect("push profile");
        let row: Option<(String, String)> =
            sqlx::query_as("SELECT entity, payload FROM sync_outbox ORDER BY id LIMIT 1")
                .fetch_optional(&p)
                .await
                .expect("q");
        let (entity, payload) = row.expect("outbox row");
        assert_eq!(entity, "game", "entity 必须单数白名单名");
        let v: serde_json::Value = serde_json::from_str(&payload).expect("payload json");
        let obj = v.as_object().expect("obj");
        assert!(obj.contains_key("normalized_title"), "snake_case 键");
        assert!(obj.contains_key("release_date"));
        assert!(obj.contains_key("cover_url"));
        assert!(
            !obj.contains_key("normalizedTitle"),
            "禁 camelCase（服务端 record 组件名 as-is）"
        );
        // 本地行同调用落库
        assert_eq!(
            scalar_str(&p, "SELECT normalized_title FROM games WHERE id = 'g1'")
                .await
                .as_deref(),
            Some("my game")
        );
        assert_eq!(
            scalar_i64(&p, "SELECT version FROM games WHERE id = 'g1'").await,
            1
        );
    }

    #[tokio::test]
    async fn push_game_tags_set_diff_enqueues_delete_and_upsert() {
        let p = pool().await;
        crate::db::games_ui::set_game_tags(&p, "g1", &[String::from("t1")])
            .await
            .expect("set tags");
        push::push_game_tags_set(&p, "g1", &[String::from("t2")])
            .await
            .expect("push diff");
        let rows: Vec<(String, String, Option<String>)> =
            sqlx::query_as("SELECT entity, op, payload FROM sync_outbox ORDER BY id")
                .fetch_all(&p)
                .await
                .expect("q");
        assert_eq!(rows.len(), 2, "差量：t2 add → upsert、t1 remove → delete");
        // 入队顺序为先 upsert（新增集合）后 delete（移除集合）；按 payload 的 tag_id 识别
        let tags: Vec<(String, String)> = rows
            .iter()
            .map(|(entity, op, payload)| {
                let v: serde_json::Value =
                    serde_json::from_str(payload.as_deref().unwrap()).expect("payload json");
                assert_eq!(entity, "game_tag");
                let obj = v.as_object().expect("obj");
                assert_eq!(obj.get("game_id").and_then(|x| x.as_str()), Some("g1"));
                (
                    op.clone(),
                    obj.get("tag_id")
                        .and_then(|x| x.as_str())
                        .unwrap_or_default()
                        .to_string(),
                )
            })
            .collect();
        assert!(
            tags.contains(&(String::from("upsert"), String::from("t2"))),
            "新增标签入队 upsert"
        );
        assert!(
            tags.contains(&(String::from("delete"), String::from("t1"))),
            "移除标签入队 delete"
        );
        // 本地集合同调用收敛
        assert_eq!(
            scalar_i64(&p, "SELECT COUNT(*) FROM game_tags WHERE tag_id = 't2'").await,
            1
        );
        assert_eq!(
            scalar_i64(&p, "SELECT COUNT(*) FROM game_tags WHERE tag_id = 't1'").await,
            0
        );
    }

    #[tokio::test]
    async fn push_profile_lifecycle_enqueues() {
        let p = pool().await;
        let id =
            push::push_profile_create(&p, "NES", "Nintendo", "emu.exe", "{rom}", ".nes", "direct")
                .await
                .expect("create");
        let row: Option<(String, String, Option<String>)> =
            sqlx::query_as("SELECT entity, op, payload FROM sync_outbox ORDER BY id DESC LIMIT 1")
                .fetch_optional(&p)
                .await
                .expect("q");
        let (entity, op, payload) = row.expect("outbox row");
        assert_eq!(entity, "emulator_profile");
        assert_eq!(op, "upsert");
        let v: serde_json::Value =
            serde_json::from_str(payload.as_deref().unwrap()).expect("payload");
        let obj = v.as_object().expect("obj");
        for key in [
            "system_name",
            "executable_path",
            "args_template",
            "rom_extensions",
            "launch_mode",
            "os",
            "arch",
        ] {
            assert!(obj.contains_key(key), "payload 缺 snake 键 {key}");
        }
        assert!(!obj.contains_key("systemName"));

        push::push_profile_update(&p, &id, "NES v2", "Nintendo", "emu2.exe", "{rom}", ".nes")
            .await
            .expect("update");
        assert_eq!(
            scalar_i64(
                &p,
                &format!("SELECT version FROM emulator_profiles WHERE id = '{id}'")
            )
            .await,
            2,
            "编辑本地版本 +1（LWW 真实生效）"
        );
        let row: Option<(i64,)> =
            sqlx::query_as("SELECT version FROM sync_outbox ORDER BY id DESC LIMIT 1")
                .fetch_optional(&p)
                .await
                .expect("q2");
        assert_eq!(row.expect("row").0, 2);

        push::push_profile_delete(&p, &id).await.expect("delete");
        assert_eq!(
            scalar_i64(
                &p,
                &format!("SELECT COUNT(*) FROM emulator_profiles WHERE id = '{id}'")
            )
            .await,
            0
        );
        let row: Option<(String, Option<String>)> =
            sqlx::query_as("SELECT op, payload FROM sync_outbox ORDER BY id DESC LIMIT 1")
                .fetch_optional(&p)
                .await
                .expect("q3");
        let (op, payload) = row.expect("row");
        assert_eq!(op, "delete");
        assert!(payload.is_none(), "删除入队不带 payload");
    }

    // ---------- mockito 契约回归（07 §490：进程内本地 server，禁依赖真实服务端） ----------

    #[tokio::test]
    async fn lobby_sync_push_singular_entity_ok() {
        let mut server = mockito::Server::new_async().await;
        let m = server
            .mock("POST", "/api/sync/push")
            .with_status(200)
            .with_header("content-type", "application/json")
            .match_body(mockito::Matcher::PartialJson(
                serde_json::json!({"device_id": "desktop"}),
            ))
            .with_body(
                r#"{"code":"ok","message":"","traceId":"t_push","data":{"applied":1,"rejected":0,"rejects":[]}}"#,
            )
            .expect(1)
            .create_async()
            .await;
        let client = crate::client::AuthAdapter::new(server.url().as_str())
            .await
            .expect("client");
        let changes = vec![ChangeWire {
            entity: String::from("game"),
            entity_id: String::from("g1"),
            op: String::from("upsert"),
            payload: Some(serde_json::json!({"id": "g1", "normalized_title": "t"})),
            version: 1,
            updated_at: None,
        }];
        let resp = push_http(&client, changes, false, "tok")
            .await
            .expect("push");
        assert_eq!(resp.applied, 1);
        assert_eq!(resp.rejected, 0);
        assert!(resp.rejects.is_empty());
        m.assert_async().await;
    }

    #[tokio::test]
    async fn lobby_sync_push_plural_entity_rejected_string() {
        let mut server = mockito::Server::new_async().await;
        let m = server
            .mock("POST", "/api/sync/push")
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(
                r#"{"code":"ok","message":"","traceId":"t_push","data":{"applied":0,"rejected":1,"rejects":["unknown entity: games"]}}"#,
            )
            .expect(1)
            .create_async()
            .await;
        let client = crate::client::AuthAdapter::new(server.url().as_str())
            .await
            .expect("client");
        // 旧客户端复数实体名 bug 的线格式（S1 级缺陷样本）：服务端 200 + rejects 串，非 400
        let changes = vec![wire("games", "g1", "upsert", 1)];
        let resp = push_http(&client, changes, false, "tok")
            .await
            .expect("push 不得因未知实体报错");
        assert_eq!(resp.rejected, 1);
        assert_eq!(resp.rejects[0], "unknown entity: games");
        m.assert_async().await;
    }

    #[tokio::test]
    async fn lobby_sync_pull_entities_cursor_modes() {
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
                r#"{"code":"ok","message":"","traceId":"t_pull","data":{"entities":{"changes":[{"id":9,"userId":1,"entity":"game","entityId":"g2","op":"upsert","version":3,"payload":"{\"id\":\"g2\",\"title\":\"Y\"}","updatedAt":"9"}]},"cursor":13}}"#,
            )
            .expect(1)
            .create_async()
            .await;
        let client = crate::client::AuthAdapter::new(server.url().as_str())
            .await
            .expect("client");
        let r0 = pull_http(&client, "tok", 0).await.expect("pull full");
        assert_eq!(r0.cursor, 12);
        assert!(
            r0.entities.contains_key("games"),
            "cursor<=0 → 全量快照复数桶"
        );
        assert!(!r0.entities.contains_key("changes"));
        let r10 = pull_http(&client, "tok", 10).await.expect("pull inc");
        assert_eq!(r10.cursor, 13);
        let rows: Vec<JournalRow> =
            serde_json::from_value(r10.entities.get("changes").unwrap().clone()).expect("journal");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].entity, "game");
        assert_eq!(rows[0].entity_id, "g2");
        assert_eq!(
            rows[0].payload.as_deref(),
            Some("{\"id\":\"g2\",\"title\":\"Y\"}"),
            "payload 为 JSON 字符串"
        );
        full.assert_async().await;
        inc.assert_async().await;
    }
}

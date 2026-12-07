// sync engine (rule-22 split)
#[allow(unused_imports)]
use super::outbox::*;
#[allow(unused_imports)]
use super::shared::*;
#[allow(unused_imports)]
use super::wire::*;
#[allow(unused_imports)]
use hermitix_net::ws::{SyncWsClient, WsConfig, WsEvent, WsHandle, CMD_CHANNEL_CAP};
#[allow(unused_imports)]
use serde::Deserialize;
#[allow(unused_imports)]
use sqlx::SqlitePool;
#[allow(unused_imports)]
use std::collections::BTreeMap;
#[allow(unused_imports)]
use std::sync::mpsc;
#[allow(unused_imports)]
use std::sync::{Arc, Mutex};

/// push 变更线格式（服务端实证 #109）：单数 entity + entity_id + op/version/payload。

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
pub(crate) enum WsEventAction {
    Trigger,
    Failed(String),
    Ignore,
}

pub(crate) fn ws_event_action(ev: WsEvent) -> WsEventAction {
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
pub(crate) fn ws_queue_gauge_line(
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

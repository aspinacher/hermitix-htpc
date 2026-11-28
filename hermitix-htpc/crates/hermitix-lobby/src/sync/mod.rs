//! 同步客户端引擎（T-E3-03/04）：outbox 补传、增量拉取、幂等应用、WS 触发。
//! M2 拍平：旧 hermit-sync lib.rs（B1 收敛后——push/pull 经 `crate::client::AuthAdapter`
//! 门面，WS 触发经 hermitix-net `SyncWsClient`，禁 reqwest/tungstenite 直依赖）。
pub mod catalog;
pub mod downloader;
pub mod installer;
pub mod push;
use hermitix_net::ws::{SyncWsClient, WsConfig, WsEvent, WsHandle};
use serde::Deserialize;
use sqlx::SqlitePool;
use std::sync::mpsc;
use std::sync::{Arc, Mutex};

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChangeWire {
    pub entity: String,
    pub id: String,
    pub op: String,
    pub payload: Option<serde_json::Value>,
    pub updated_at: String,
    /// 服务端 2026-11-18 前的 pull 响应缺 version 字段——default 1 兼容旧服务端。
    #[serde(default)]
    pub version: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub force: Option<bool>,
}

#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct PushReq {
    device_id: String,
    changes: Vec<ChangeWire>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PushResp {
    accepted: Vec<String>,
    conflicts: Vec<serde_json::Value>,
    #[allow(dead_code)] // wire 字段：push 响应携带，但游标以 pull 响应为准；保留保服务端契约
    next_cursor: i64,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PullResp {
    changes: Vec<ChangeWire>,
    next_cursor: i64,
    has_more: bool,
}

enum Cmd {
    SetToken(String),
    ClearToken,
    Trigger,
}

#[derive(Clone)]
pub struct SyncEngine {
    tx: mpsc::Sender<Cmd>,
}

/// 本地写入后投递 outbox（op = upsert | delete）。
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
                        // push：DB 段 -> HTTP 段（异步上下文之外）-> DB 段
                        let push_part = rt.block_on(async { collect_outbox(&pool).await });
                        if let Ok((rows, changes)) = push_part {
                            if !changes.is_empty() {
                                match rt.block_on(async { push_http(&client, changes, &tok).await })
                                {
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
                        // pull：DB 段 -> HTTP 段 -> DB 段
                        let cursor = match rt.block_on(async { read_cursor(&pool).await }) {
                            Ok(c) => c,
                            Err(e) => {
                                eprintln!("[sync] cursor error: {e}");
                                0
                            }
                        };
                        // pull 分页闭环：has_more 为真则按 next_cursor 续拉，
                        // 直到取完（避免 >limit 变更被静默截断）；每页即落库并推进游标
                        let mut cursor = cursor;
                        loop {
                            match rt.block_on(async { pull_http(&client, &tok, cursor).await }) {
                                Ok(resp) => {
                                    let more = resp.has_more;
                                    let next = resp.next_cursor;
                                    if let Err(e) =
                                        rt.block_on(async { apply_and_save(&pool, &resp).await })
                                    {
                                        eprintln!("[sync] apply error: {e}");
                                        break;
                                    }
                                    if !more {
                                        break;
                                    }
                                    cursor = next;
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
                    // WS 事件轮询：Push → 自投递 Trigger；Failed（终态：URL 非法/鉴权失败/
                    // 句柄关闭竞态）→ 记日志清句柄下轮重建；通道关闭（会话任务退出）→ 同样重建。
                    // Disconnected/Reconnecting 由 net 内部指数退避自愈，不重建。
                    if let Some(rx) = &mut ws_rx {
                        let mut failed = false;
                        while let Ok(ev) = rx.try_recv() {
                            match ev {
                                WsEvent::Push(_) => {
                                    let _ = tx_trig.send(Cmd::Trigger);
                                }
                                WsEvent::Failed(msg) => {
                                    eprintln!("[sync] ws session failed: {msg}");
                                    failed = true;
                                    break;
                                }
                                _ => {}
                            }
                        }
                        if failed || rx.is_closed() {
                            if let Some(h) = ws_handle.take() {
                                h.close();
                            }
                            ws_rx = None;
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
    entity_id: String,
}

/// DB 阶段：读取待推送行并构造变更。
async fn collect_outbox(pool: &SqlitePool) -> Result<(Vec<OutboxRow>, Vec<ChangeWire>), String> {
    let rows: Vec<(i64, String, String, String, Option<String>, String, i64, bool)> = sqlx::query_as(
        "SELECT id, entity, entity_id, op, payload, updated_at, version, force_flag FROM sync_outbox WHERE pushed = 0 ORDER BY id LIMIT 500",
    )
    .fetch_all(pool)
    .await
    .map_err(|e| format!("outbox read: {e}"))?;
    let mut changes: Vec<ChangeWire> = Vec::new();
    let mut out_rows: Vec<OutboxRow> = Vec::new();
    for (id, entity, entity_id, op, payload, updated_at, version, force_flag) in rows {
        let payload_value = match &payload {
            Some(p) if !p.is_empty() => serde_json::from_str::<serde_json::Value>(p).ok(),
            _ => None,
        };
        changes.push(ChangeWire {
            entity: entity.clone(),
            id: entity_id.clone(),
            op: op.clone(),
            payload: payload_value,
            updated_at: updated_at.clone(),
            version,
            force: Some(force_flag),
        });
        out_rows.push(OutboxRow { id, entity_id });
    }
    Ok((out_rows, changes))
}

/// HTTP 阶段（async）：经 AuthAdapter 门面推送并落冲突记录（冲突记录写回交给 mark 阶段）。
async fn push_http(
    client: &crate::client::AuthAdapter,
    changes: Vec<ChangeWire>,
    token: &str,
) -> Result<PushResp, String> {
    client
        .post_json(
            "/api/sync/push",
            &PushReq {
                device_id: String::from("desktop"),
                changes,
            },
            Some(token),
        )
        .await
        .map_err(http_err)
}

/// DB 阶段：标记已处理 + 保存冲突。
async fn mark_pushed(pool: &SqlitePool, rows: &[OutboxRow], resp: &PushResp) -> Result<(), String> {
    for c in &resp.conflicts {
        let entity = c.get("entity").and_then(|v| v.as_str()).unwrap_or("?");
        let cid = c.get("id").and_then(|v| v.as_str()).unwrap_or("?");
        sqlx::query(
            "INSERT INTO sync_conflicts(entity, entity_id, payload, created_at) VALUES(?,?,?,?)",
        )
        .bind(entity)
        .bind(cid)
        .bind(c.to_string())
        .bind(chrono_now())
        .execute(pool)
        .await
        .map_err(|e| format!("conflict save: {e}"))?;
    }
    for row in rows {
        let accepted = resp.accepted.iter().any(|a| a == &row.entity_id);
        let conflicted = resp
            .conflicts
            .iter()
            .any(|c| c.get("id").and_then(|v| v.as_str()) == Some(row.entity_id.as_str()));
        if accepted || conflicted {
            sqlx::query("UPDATE sync_outbox SET pushed = 1 WHERE id = ?")
                .bind(row.id)
                .execute(pool)
                .await
                .map_err(|e| format!("outbox mark: {e}"))?;
        }
    }
    Ok(())
}

/// DB 阶段：读取游标。
async fn read_cursor(pool: &SqlitePool) -> Result<i64, String> {
    Ok(sqlx::query_as::<_, (i64,)>(
        "SELECT CAST(value AS INTEGER) FROM app_settings WHERE key = 'sync_cursor'",
    )
    .fetch_optional(pool)
    .await
    .map_err(|e| format!("cursor read: {e}"))?
    .map(|r| r.0)
    .unwrap_or(0))
}

/// HTTP 阶段（async）：经 AuthAdapter 门面增量拉取。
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

/// DB 阶段：应用变更并保存游标。
async fn apply_and_save(pool: &SqlitePool, resp: &PullResp) -> Result<(), String> {
    for c in &resp.changes {
        apply_change(pool, c).await;
    }
    sqlx::query("INSERT INTO app_settings(key, value) VALUES('sync_cursor', ?) ON CONFLICT(key) DO UPDATE SET value = excluded.value")
        .bind(resp.next_cursor.to_string())
        .execute(pool)
        .await
        .map_err(|e| format!("cursor save: {e}"))?;
    Ok(())
}

async fn apply_change(pool: &SqlitePool, c: &ChangeWire) {
    let _ = match (c.entity.as_str(), c.op.as_str()) {
        ("games", "upsert") => upsert_game(pool, c).await,
        ("games", "delete") => {
            sqlx::query("UPDATE games SET deleted = 1, version = ? WHERE id = ? AND version < ?")
                .bind(c.version)
                .bind(&c.id)
                .bind(c.version)
                .execute(pool)
                .await
                .map(|_| ())
                .map_err(|e| format!("delete games: {e}"))
        }
        ("favorites", "upsert") => upsert_simple(pool, "favorites", c, &["game_id"]).await,
        ("favorites", "delete") => delete_simple(pool, "favorites", c).await,
        ("tags", "upsert") => upsert_simple(pool, "tags", c, &["name", "color"]).await,
        ("tags", "delete") => delete_simple(pool, "tags", c).await,
        ("play_sessions", "upsert") => {
            upsert_simple(
                pool,
                "play_sessions",
                c,
                &[
                    "item_id",
                    "device_id",
                    "started_at",
                    "ended_at",
                    "duration_secs",
                ],
            )
            .await
        }
        ("play_sessions", "delete") => delete_simple(pool, "play_sessions", c).await,
        // 目录中心 C2a：game_tags 关联 + 模拟器档案（P5/P7）
        ("game_tags", "upsert") => apply_game_tag(pool, c).await,
        ("game_tags", "delete") => delete_game_tag(pool, c).await,
        ("emulator_profiles", "upsert") => apply_emulator_profile(pool, c).await,
        ("emulator_profiles", "delete") => delete_emulator_profile_sync(pool, c).await,
        _ => Ok(()), // 其余实体随后续批次接入
    };
}

async fn upsert_game(pool: &SqlitePool, c: &ChangeWire) -> Result<(), String> {
    let Some(p) = &c.payload else { return Ok(()) };
    let id = p
        .get("id")
        .and_then(|v| v.as_str())
        .unwrap_or(c.id.as_str());
    let title = p.get("title").and_then(|v| v.as_str()).unwrap_or("");
    let nt = p
        .get("normalizedTitle")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let summary = p.get("summary").and_then(|v| v.as_str());
    let release = p.get("releaseDate").and_then(|v| v.as_str());
    let cover = p.get("coverUrl").and_then(|v| v.as_str());
    let rating = p.get("rating").and_then(|v| v.as_f64());
    let updated = p
        .get("updatedAt")
        .and_then(|v| v.as_str())
        .unwrap_or(c.updated_at.as_str());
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

/// 通用简单实体 upsert：列 = id + payload 中指定字段 + version/updated_at/deleted。
async fn upsert_simple(
    pool: &SqlitePool,
    table: &str,
    c: &ChangeWire,
    fields: &[&str],
) -> Result<(), String> {
    let Some(p) = &c.payload else { return Ok(()) };
    let mut cols = vec![String::from("id")];
    let mut binds: Vec<String> = vec![c.id.clone()];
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
    binds.push(c.updated_at.clone());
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
        .bind(&c.id)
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

/// 从 payload 取 (gameId, tagId)，缺失时退回解析复合 id "gameId:tagId"（快照 id 口径）。
fn tag_pair(c: &ChangeWire) -> Option<(String, String)> {
    if let Some(p) = &c.payload {
        let g = p.get("gameId").and_then(|v| v.as_str());
        let t = p.get("tagId").and_then(|v| v.as_str());
        if let (Some(g), Some(t)) = (g, t) {
            if !g.is_empty() && !t.is_empty() {
                return Some((String::from(g), String::from(t)));
            }
        }
    }
    c.id.split_once(':')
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
        .unwrap_or(c.id.as_str());
    let name = p.get("name").and_then(|v| v.as_str()).unwrap_or("");
    let system = p.get("systemName").and_then(|v| v.as_str()).unwrap_or("");
    let exe = p.get("executablePath").and_then(|v| v.as_str());
    let args = p.get("argsTemplate").and_then(|v| v.as_str()).unwrap_or("");
    let exts = p
        .get("romExtensions")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let mode = p
        .get("launchMode")
        .and_then(|v| v.as_str())
        .unwrap_or("direct");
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
    .bind(c.updated_at.as_str())
    .bind(c.updated_at.as_str())
    .bind(c.version)
    .execute(pool)
    .await
    .map(|_| ())
    .map_err(|e| format!("apply emulator_profiles: {e}"))
}

/// 档案删除：硬删（本地列表按 is_template=0 过滤，软删行仍会出现在列表）。
async fn delete_emulator_profile_sync(pool: &SqlitePool, c: &ChangeWire) -> Result<(), String> {
    sqlx::query("DELETE FROM core_mappings WHERE profile_id = ?")
        .bind(&c.id)
        .execute(pool)
        .await
        .map(|_| ())
        .map_err(|e| format!("delete profile mappings: {e}"))?;
    sqlx::query("DELETE FROM emulator_profiles WHERE id = ?")
        .bind(&c.id)
        .execute(pool)
        .await
        .map(|_| ())
        .map_err(|e| format!("delete emulator_profiles: {e}"))
}

/// 请求全量重同步：游标清零，下一轮 pull 走快照（LWW 保证服务端版本胜出）。
pub async fn request_resync(pool: &SqlitePool) -> Result<(), String> {
    sqlx::query("INSERT INTO app_settings(key, value) VALUES('sync_cursor', '0') ON CONFLICT(key) DO UPDATE SET value = '0'")
        .execute(pool)
        .await
        .map(|_| ())
        .map_err(|e| format!("resync: {e}"))
}

fn chrono_now() -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis();
    format!("{now}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::sqlite::SqlitePoolOptions;

    async fn pool() -> SqlitePool {
        let p = SqlitePoolOptions::new()
            .connect("sqlite::memory:")
            .await
            .unwrap();
        crate::db::run_migrations(&p).await.unwrap();
        p
    }

    fn change(entity: &str, id: &str, op: &str, payload: serde_json::Value) -> ChangeWire {
        ChangeWire {
            entity: String::from(entity),
            id: String::from(id),
            op: String::from(op),
            payload: Some(payload),
            updated_at: String::from("2026-11-18T00:00:00Z"),
            version: 1,
            force: Some(false),
        }
    }

    #[tokio::test]
    async fn game_tag_apply_upsert_delete() {
        let p = pool().await;
        sqlx::query("INSERT INTO games(id, title, normalized_title, version, updated_at) VALUES('g1', 'T', 't', 1, 'now')")
            .execute(&p).await.unwrap();
        sqlx::query("INSERT INTO tags(id, user_id, name, version, updated_at, deleted) VALUES('t1', 'local', 'act', 1, 'now', 0)")
            .execute(&p).await.unwrap();
        apply_change(
            &p,
            &change(
                "game_tags",
                "x1",
                "upsert",
                serde_json::json!({"gameId": "g1", "tagId": "t1"}),
            ),
        )
        .await;
        let (n,): (i64,) =
            sqlx::query_as("SELECT COUNT(*) FROM game_tags WHERE game_id = 'g1' AND tag_id = 't1'")
                .fetch_one(&p)
                .await
                .unwrap();
        assert_eq!(n, 1);
        apply_change(
            &p,
            &change(
                "game_tags",
                "x1",
                "delete",
                serde_json::json!({"gameId": "g1", "tagId": "t1"}),
            ),
        )
        .await;
        let (n,): (i64,) =
            sqlx::query_as("SELECT COUNT(*) FROM game_tags WHERE game_id = 'g1' AND tag_id = 't1'")
                .fetch_one(&p)
                .await
                .unwrap();
        assert_eq!(n, 0);
    }

    #[tokio::test]
    async fn game_tag_composite_id_fallback() {
        let p = pool().await;
        // 复合 id 兜底：无 payload 时按 "gid:tid" 解析（空库无行，验证不 panic 不报错）
        let mut c = change("game_tags", "g9:t9", "delete", serde_json::json!({}));
        apply_change(&p, &c).await;
        c.payload = None;
        apply_change(&p, &c).await;
    }

    #[tokio::test]
    async fn emulator_profile_platform_filter_and_lww() {
        let p = pool().await;
        let (os, arch) = local_platform();
        apply_change(&p, &change("emulator_profiles", "p1", "upsert", serde_json::json!({
            "name": "RetroArch", "systemName": "多系统", "os": os.clone(), "arch": arch.clone(),
            "executablePath": "C:/ra.exe", "argsTemplate": "-L {core} {rom}",
            "romExtensions": "nes;sfc", "launchMode": "retroarch"
        }))).await;
        let row: Option<(String, String)> =
            sqlx::query_as("SELECT name, scope FROM emulator_profiles WHERE id = 'p1'")
                .fetch_optional(&p)
                .await
                .unwrap();
        assert_eq!(
            row,
            Some((String::from("RetroArch"), String::from("synced")))
        );
        // 异平台 → 跳过
        let other_os = if os == "windows" { "linux" } else { "windows" };
        apply_change(
            &p,
            &change(
                "emulator_profiles",
                "p2",
                "upsert",
                serde_json::json!({
                    "name": "MAME", "systemName": "街机", "os": other_os, "arch": "x64",
                    "executablePath": "/usr/bin/mame", "argsTemplate": "{rom}",
                    "romExtensions": "zip", "launchMode": "standalone"
                }),
            ),
        )
        .await;
        let (n,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM emulator_profiles WHERE id = 'p2'")
            .fetch_one(&p)
            .await
            .unwrap();
        assert_eq!(n, 0);
        // 旧版本不覆盖（LWW）
        let stale = ChangeWire {
            version: 0,
            ..change(
                "emulator_profiles",
                "p1",
                "upsert",
                serde_json::json!({"name": "旧", "os": os.clone(), "arch": arch.clone()}),
            )
        };
        apply_change(&p, &stale).await;
        let (name,): (String,) =
            sqlx::query_as("SELECT name FROM emulator_profiles WHERE id = 'p1'")
                .fetch_one(&p)
                .await
                .unwrap();
        assert_eq!(name, "RetroArch");
        // delete → 硬删
        apply_change(
            &p,
            &change("emulator_profiles", "p1", "delete", serde_json::json!({})),
        )
        .await;
        let (n,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM emulator_profiles WHERE id = 'p1'")
            .fetch_one(&p)
            .await
            .unwrap();
        assert_eq!(n, 0);
    }

    #[tokio::test]
    async fn platform_alias_normalization() {
        // x86_64/amd64 归一为 x64；aarch64 归一为 arm64
        assert_eq!(arch_alias("x86_64"), "x64");
        assert_eq!(arch_alias("amd64"), "x64");
        assert_eq!(arch_alias("aarch64"), "arm64");
        // 缺 arch → 视为匹配；os 不匹配 → 跳过
        assert!(profile_matches_local_platform(
            Some(std::env::consts::OS),
            None
        ));
        let other = if std::env::consts::OS == "windows" {
            "linux"
        } else {
            "windows"
        };
        assert!(!profile_matches_local_platform(Some(other), None));
    }

    #[tokio::test]
    async fn push_wrappers_enqueue_outbox_rows() {
        let p = pool().await;
        sqlx::query("INSERT INTO games(id, title, normalized_title, version, updated_at) VALUES('g1', 'Contra', 'contra', 1, 'now')")
            .execute(&p).await.unwrap();
        sqlx::query("INSERT INTO tags(id, user_id, name, version, updated_at, deleted) VALUES('t1', 'local', 'act', 1, 'now', 0)")
            .execute(&p).await.unwrap();

        crate::sync::push::push_game_profile(
            &p,
            "g1",
            "Contra III",
            Some("简介"),
            Some("2020-01-02"),
            Some("http://c/1.png"),
            Some(8.5),
        )
        .await
        .unwrap();
        let (v, op): (i64, String) = sqlx::query_as(
            "SELECT version, op FROM sync_outbox WHERE entity = 'games' AND entity_id = 'g1'",
        )
        .fetch_one(&p)
        .await
        .unwrap();
        assert_eq!((v, op.as_str()), (2, "upsert"));
        let (sum, rd, rating): (Option<String>, Option<String>, Option<f64>) =
            sqlx::query_as("SELECT summary, release_date, rating FROM games WHERE id = 'g1'")
                .fetch_one(&p)
                .await
                .unwrap();
        assert_eq!(sum.as_deref(), Some("简介"));
        assert_eq!(rd.as_deref(), Some("2020-01-02"));
        assert_eq!(rating, Some(8.5));

        crate::sync::push::push_game_tags_set(&p, "g1", &[String::from("t1")])
            .await
            .unwrap();
        let (n,): (i64,) =
            sqlx::query_as("SELECT COUNT(*) FROM sync_outbox WHERE entity = 'game_tags'")
                .fetch_one(&p)
                .await
                .unwrap();
        assert_eq!(n, 1, "one added link → one change");
        let (links,): (i64,) =
            sqlx::query_as("SELECT COUNT(*) FROM game_tags WHERE game_id = 'g1'")
                .fetch_one(&p)
                .await
                .unwrap();
        assert_eq!(links, 1);

        crate::sync::push::push_game_tags_set(&p, "g1", &[])
            .await
            .unwrap();
        let (dels,): (i64,) = sqlx::query_as(
            "SELECT COUNT(*) FROM sync_outbox WHERE entity = 'game_tags' AND op = 'delete'",
        )
        .fetch_one(&p)
        .await
        .unwrap();
        assert_eq!(dels, 1);
        let (links,): (i64,) =
            sqlx::query_as("SELECT COUNT(*) FROM game_tags WHERE game_id = 'g1'")
                .fetch_one(&p)
                .await
                .unwrap();
        assert_eq!(links, 0);

        let pid = crate::sync::push::push_profile_create(
            &p,
            "Mesen",
            "NES",
            "C:/m.exe",
            "{rom}",
            "nes",
            "standalone",
        )
        .await
        .unwrap();
        let (v,): (i64,) = sqlx::query_as("SELECT version FROM emulator_profiles WHERE id = ?")
            .bind(&pid)
            .fetch_one(&p)
            .await
            .unwrap();
        assert_eq!(v, 1);
        crate::sync::push::push_profile_update(
            &p,
            &pid,
            "Mesen2",
            "NES",
            "C:/m2.exe",
            "{rom}",
            "nes;gb",
        )
        .await
        .unwrap();
        let (v2, name): (i64, String) =
            sqlx::query_as("SELECT version, name FROM emulator_profiles WHERE id = ?")
                .bind(&pid)
                .fetch_one(&p)
                .await
                .unwrap();
        assert_eq!((v2, name.as_str()), (2, "Mesen2"));
        crate::sync::push::push_profile_delete(&p, &pid)
            .await
            .unwrap();
        let (gone,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM emulator_profiles WHERE id = ?")
            .bind(&pid)
            .fetch_one(&p)
            .await
            .unwrap();
        assert_eq!(gone, 0);
        let (dels,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM sync_outbox WHERE entity = 'emulator_profiles' AND op = 'delete' AND entity_id = ?").bind(&pid).fetch_one(&p).await.unwrap();
        assert_eq!(dels, 1);
    }
}

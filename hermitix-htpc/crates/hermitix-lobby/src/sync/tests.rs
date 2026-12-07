#![cfg(test)]
use super::engine::*;
use super::outbox::*;
use super::platform::*;
use super::push;
use super::wire::*;
use super::*;
use hermitix_net::ws::{WsEvent, CMD_CHANNEL_CAP};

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
    let id = push::push_profile_create(&p, "NES", "Nintendo", "emu.exe", "{rom}", ".nes", "direct")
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
    let v: serde_json::Value = serde_json::from_str(payload.as_deref().unwrap()).expect("payload");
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

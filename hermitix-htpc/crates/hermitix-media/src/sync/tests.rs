#![cfg(test)]
use super::pipeline::*;
use super::wire::*;
use super::*;
use crate::db::outbox::{self, OutboxEntry};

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
    let dup = sqlx::query("INSERT INTO sync_state(entity_type, cursor) VALUES('media_mark', 6)")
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

#![cfg(test)]
use super::super::*;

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

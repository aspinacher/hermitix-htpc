#![cfg(test)]
#[allow(unused_imports)]
use super::super::outbox::*;
#[allow(unused_imports)]
use super::super::platform::*;
#[allow(unused_imports)]
use super::super::shared::*;
#[allow(unused_imports)]
use super::super::wire::*;
#[allow(unused_imports)]
use super::super::*;
#[allow(unused_imports)]
use super::common::*;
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

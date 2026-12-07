#![cfg(test)]
use super::super::pipeline::*;
use super::super::*;
use super::common::*;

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

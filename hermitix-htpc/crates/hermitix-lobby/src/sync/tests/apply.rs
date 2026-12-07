#![cfg(test)]
#[allow(unused_imports)]
use super::super::engine::*;
#[allow(unused_imports)]
use super::super::outbox::*;
#[allow(unused_imports)]
use super::super::*;
#[allow(unused_imports)]
use super::common::*;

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

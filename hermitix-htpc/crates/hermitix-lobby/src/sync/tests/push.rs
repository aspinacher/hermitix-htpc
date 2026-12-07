#![cfg(test)]
#[allow(unused_imports)]
use super::super::outbox::*;
#[allow(unused_imports)]
use super::super::push::*;
#[allow(unused_imports)]
use super::super::wire::*;
#[allow(unused_imports)]
use super::super::*;
#[allow(unused_imports)]
use super::common::*;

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

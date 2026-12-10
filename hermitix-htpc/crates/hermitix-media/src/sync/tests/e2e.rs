#![cfg(test)]
use super::super::pipeline::*;
use super::super::*;
use super::common::*;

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
    // user_version 由 run_migrations 置为迁移清单最大值（0001~0004 → 4）
    let version: i64 = sqlx::query_scalar("PRAGMA user_version")
        .fetch_one(&p)
        .await
        .expect("user_version");
    assert_eq!(
        version, 4,
        "0002_sync_state 应已入列（且 0003 补报表 / 0004 书签表在列）"
    );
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

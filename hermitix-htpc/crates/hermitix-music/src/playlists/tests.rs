#![cfg(test)]
#[allow(unused_imports)]
use super::common::*;
#[allow(unused_imports)]
use super::*;
#[allow(unused_imports)]
use crate::client::{MusicClient, MusicError};
#[allow(unused_imports)]
use crate::db::{
    self, favorites,
    local::{self, QueueRow},
    playlists::{self, PlaylistRow, PlaylistTrackRow},
};
#[allow(unused_imports)]
use crate::library::{current_user_id, db_err, validate_id};
#[allow(unused_imports)]
use hermitix_net::{Queue, UserInfo};
#[allow(unused_imports)]
use serde::{Deserialize, Serialize};
#[allow(unused_imports)]
use sqlx::SqlitePool;

#[allow(unused_imports)]
use super::*;
#[allow(unused_imports)]
use crate::db::run_migrations;

async fn pool() -> SqlitePool {
    let pool = crate::db::connect("sqlite::memory:").await.unwrap();
    run_migrations(&pool).await.unwrap();
    pool
}

async fn logged_client(server: &mockito::Server) -> MusicClient {
    logged_client_as(server, "u1").await
}

/// 任意 user_id 的已登录客户端（Bearer 由 TokenStore 注入，mock 不校验令牌；
/// 越权回归用 u2 身份打 u1 的私有歌单）。
async fn logged_client_as(server: &mockito::Server, user_id: &str) -> MusicClient {
    let client = MusicClient::connect(server.url().as_str())
        .await
        .expect("client");
    client
        .tokens()
        .apply(
            String::from("at-test"),
            Some(String::from("rt-test")),
            3600,
            Some(UserInfo {
                user_id: user_id.into(),
                username: String::from("tester"),
                ..Default::default()
            }),
        )
        .await;
    client
}

fn envelope(data: serde_json::Value) -> String {
    serde_json::json!({"code":"ok","message":"","traceId":"t-music","data":data}).to_string()
}

fn playlist_dto_json(id: &str, name: &str) -> serde_json::Value {
    serde_json::json!({"id":id,"userId":"u1","name":name,"createdAt":"2026-10-01T00:00:00.000Z"})
}

fn playlist_row(id: &str, name: &str) -> PlaylistRow {
    PlaylistRow {
        id: id.into(),
        user_id: "u1".into(),
        name: name.into(),
        shared: false,
        created_at: Some("2026-10-01T00:00:00.000Z".into()),
        deleted: false,
        deleted_at: None,
    }
}

/// outbox 条目投影（entity_type/entity_id/op/payload/client_seq）。
async fn outbox_rows(pool: &SqlitePool) -> Vec<(String, String, String, Option<String>, i64)> {
    sqlx::query_as(
        "SELECT entity_type, entity_id, op, payload, client_seq FROM sync_outbox ORDER BY id",
    )
    .fetch_all(pool)
    .await
    .unwrap()
}

/// outbox payload 组串收口：id 含 JSON 特殊字符仍产出合法 JSON（D30 回归）。
#[test]
fn payload_json_escapes_special_chars() {
    let p = payload_json(&serde_json::json!({"id": "a\"b\\c\n\t", "n": 7})).unwrap();
    let v: serde_json::Value = serde_json::from_str(&p).expect("payload 恒为合法 JSON");
    assert_eq!(v["id"], "a\"b\\c\n\t");
    assert_eq!(v["n"], 7);
}

/// 纯函数：DTO→镜像行保留本地 shared 列（MUS-24 LWW 归属本地）。
#[test]
fn playlist_from_dto_preserves_local_shared() {
    let mut existing = playlist_row("p1", "旧名");
    existing.shared = true;
    let dto: PlaylistDto = serde_json::from_value(playlist_dto_json("p1", "新名")).unwrap();
    let row = playlist_from_dto(&dto, Some(&existing));
    assert_eq!(row.name, "新名");
    assert!(row.shared, "shared 本地列不被镜像覆写");
    let fresh = playlist_from_dto(&dto, None);
    assert!(!fresh.shared);
}

#[test]
fn current_track_id_bounds_checked() {
    let ids = vec!["t1".to_string(), "t2".to_string()];
    assert_eq!(current_track_id(&ids, 0).as_deref(), Some("t1"));
    assert_eq!(current_track_id(&ids, 1).as_deref(), Some("t2"));
    assert_eq!(current_track_id(&ids, 2), None);
    assert_eq!(current_track_id(&ids, -1), None);
    assert_eq!(current_track_id(&[], 0), None);
}

/// 队列快照往返 + 损坏 JSON 容错（不阻断播放器启动）。
#[tokio::test]
async fn queue_snapshot_roundtrip_and_corrupt_tolerated() {
    let p = pool().await;
    assert!(load_queue(&p, "u1").await.unwrap().is_none());
    save_queue(&p, "u1", &["t1", "t2", "t1"], 1).await.unwrap();
    let (ids, idx) = load_queue(&p, "u1").await.unwrap().unwrap();
    assert_eq!(ids, vec!["t1", "t2", "t1"]);
    assert_eq!(idx, 1);
    assert_eq!(current_track_id(&ids, idx).as_deref(), Some("t2"));
    // 直接写坏快照 → 解析为空表（decode_queue_items 不抛错），行仍在、
    // current_index 保留：空表即「当作无队列」，不阻断播放器启动。
    sqlx::query("UPDATE music_play_queues SET items_json = 'not-json' WHERE user_id = 'u1'")
        .execute(&p)
        .await
        .unwrap();
    assert_eq!(load_queue(&p, "u1").await.unwrap(), Some((Vec::new(), 1)));
}

/// 歌单刷新 + 本地优先：mock 回 1 条 → 镜像落库；离线（零 mock）仍读本地。
#[tokio::test]
async fn playlists_refresh_and_offline_local_first() {
    let mut server = mockito::Server::new_async().await;
    let m = server
        .mock("GET", "/api/music/playlists")
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(envelope(serde_json::json!([playlist_dto_json(
            "p1", "夜曲"
        )])))
        .expect(1)
        .create_async()
        .await;
    let client = logged_client(&server).await;
    let p = pool().await;
    let rows = list_playlists(&client, &p, "u1").await.unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].name, "夜曲");
    m.assert_async().await;

    let offline = mockito::Server::new_async().await;
    let client2 = logged_client(&offline).await;
    let rows2 = list_playlists(&client2, &p, "u1").await.unwrap();
    assert_eq!(rows2.len(), 1, "离线兜底读本地");
}

/// 创建歌单：POST 200 实体 → 镜像 + outbox upsert 同事务（payload 含实体 JSON）。
#[tokio::test]
async fn create_playlist_mirrors_and_enqueues_in_one_tx() {
    let mut server = mockito::Server::new_async().await;
    let m = server
        .mock("POST", "/api/music/playlists")
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(envelope(playlist_dto_json("p9", "新歌单")))
        .expect(1)
        .create_async()
        .await;
    let client = logged_client(&server).await;
    let p = pool().await;
    let row = create_playlist(&client, &p, "  新歌单  ").await.unwrap();
    assert_eq!(row.id, "p9");
    assert_eq!(row.name, "新歌单", "入参 trim 后上送");
    let entries = outbox_rows(&p).await;
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].0, ENTITY_PLAYLIST);
    assert_eq!(entries[0].1, "p9");
    assert_eq!(entries[0].2, "upsert");
    assert!(entries[0]
        .3
        .as_deref()
        .unwrap()
        .contains("\"name\":\"新歌单\""));
    assert_eq!(entries[0].4, 1, "首条 client_seq=1");
    m.assert_async().await;
}

/// 创建失败（400）：上抛 + 本地零落账（无镜像行、无 outbox）。
#[tokio::test]
async fn create_playlist_rejection_leaves_no_local_trace() {
    let mut server = mockito::Server::new_async().await;
    server
        .mock("POST", "/api/music/playlists")
        .with_status(400)
        .with_header("content-type", "application/json")
        .with_body(envelope(serde_json::Value::Null))
        .expect(1)
        .create_async()
        .await;
    let client = logged_client(&server).await;
    let p = pool().await;
    assert!(
        create_playlist(&client, &p, "").await.is_err(),
        "空白名本地前置拒"
    );
    // 400 信封（服务端拒）：本地不留痕。
    server
        .mock("POST", "/api/music/playlists")
        .with_status(400)
        .expect(1)
        .create_async()
        .await;
    assert!(create_playlist(&client, &p, "坏名").await.is_err());
    let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM music_playlists")
        .fetch_one(&p)
        .await
        .unwrap();
    assert_eq!(n, 0, "服务端拒收后本地零落账");
    assert!(outbox_rows(&p).await.is_empty());
}

/// 删除歌单：204 → 本地 tombstone + outbox delete 同事务。
#[tokio::test]
async fn delete_playlist_tombstones_and_enqueues_delete() {
    let mut server = mockito::Server::new_async().await;
    server
        .mock("DELETE", "/api/music/playlists/p1")
        .with_status(204)
        .expect(1)
        .create_async()
        .await;
    let client = logged_client(&server).await;
    let p = pool().await;
    playlists::upsert_playlists(&p, &[playlist_row("p1", "夜曲")])
        .await
        .unwrap();
    delete_playlist(&client, &p, "p1").await.unwrap();
    let row = playlists::get_playlist(&p, "p1").await.unwrap().unwrap();
    assert!(row.deleted);
    assert!(row.deleted_at.is_some());
    let rows = playlists::list_playlists(&p, "u1").await.unwrap();
    assert!(rows.is_empty(), "排 deleted");
    let entries = outbox_rows(&p).await;
    assert_eq!(entries[0].2, "delete");
    assert_eq!(entries[0].0, ENTITY_PLAYLIST);
}

/// 入队曲目：本地 dirty 行 + outbox upsert 同事务 → 在线 ack {position:1} 清 dirty；
/// D-MUS-03 重复入队两行 position 1/2。
#[tokio::test]
async fn add_playlist_track_local_first_then_ack_clears_dirty() {
    let mut server = mockito::Server::new_async().await;
    let m = server
        .mock("POST", "/api/music/playlists/p1/tracks")
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(envelope(serde_json::json!({
            "playlistId":"p1","trackId":"t1","position":1
        })))
        .expect(1)
        .create_async()
        .await;
    let m2 = server
        .mock("POST", "/api/music/playlists/p1/tracks")
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(envelope(serde_json::json!({
            "playlistId":"p1","trackId":"t1","position":2
        })))
        .expect(1)
        .create_async()
        .await;
    let client = logged_client(&server).await;
    let p = pool().await;
    playlists::upsert_playlists(&p, &[playlist_row("p1", "夜曲")])
        .await
        .unwrap();
    assert_eq!(
        add_playlist_track(&client, &p, "p1", "t1").await.unwrap(),
        1
    );
    assert_eq!(
        add_playlist_track(&client, &p, "p1", "t1").await.unwrap(),
        2
    );
    let rows = list_playlist_tracks(&p, "u1", "p1").await.unwrap();
    assert_eq!(rows.len(), 2, "D-MUS-03 忠实容纳重复行");
    assert_eq!(
        rows.iter().map(|r| r.position).collect::<Vec<_>>(),
        vec![1, 2]
    );
    assert!(rows.iter().all(|r| !r.dirty), "在线 ack 后 dirty 清零");
    // outbox 两条 upsert（实体=歌单），client_seq 单调。
    let entries = outbox_rows(&p).await;
    assert_eq!(entries.len(), 2);
    assert!(entries
        .iter()
        .all(|e| e.0 == ENTITY_PLAYLIST && e.2 == "upsert"));
    assert_eq!(entries[0].4 + 1, entries[1].4, "client_seq 单调递增");
    assert!(entries[0]
        .3
        .as_deref()
        .unwrap()
        .contains("\"trackId\":\"t1\""));
    m.assert_async().await;
    m2.assert_async().await;
}

/// 在线写失败（404）：本地 dirty 行保留 + 返回本地 position（未来同步引擎重推）。
#[tokio::test]
async fn add_playlist_track_offline_keeps_dirty_local_row() {
    let mut server = mockito::Server::new_async().await;
    server
        .mock("POST", "/api/music/playlists/p1/tracks")
        .with_status(404)
        .expect(1)
        .create_async()
        .await;
    let client = logged_client(&server).await;
    let p = pool().await;
    playlists::upsert_playlists(&p, &[playlist_row("p1", "夜曲")])
        .await
        .unwrap();
    assert_eq!(
        add_playlist_track(&client, &p, "p1", "t9").await.unwrap(),
        1
    );
    let rows = list_playlist_tracks(&p, "u1", "p1").await.unwrap();
    assert_eq!(rows.len(), 1);
    assert!(rows[0].dirty, "离线保留 dirty 待重推");
    assert_eq!(rows[0].track_id, "t9");
}

/// RT-9 越权写回归：u2 客户端对 u1 私有歌单 add/remove → 本地前置拒（Validation）、
/// 零落账（无 dirty 行/无 outbox）、不发在线请求（零 mock 暴露即证）。
#[tokio::test]
async fn playlist_track_write_rejects_foreign_playlist_locally() {
    let server = mockito::Server::new_async().await; // 零 mock：任何在线请求即 404
    let client = logged_client_as(&server, "u2").await;
    let p = pool().await;
    playlists::upsert_playlists(&p, &[playlist_row("p1", "夜曲")]) // u1 私有歌单
        .await
        .unwrap();
    assert!(
        matches!(
            add_playlist_track(&client, &p, "p1", "t1").await,
            Err(MusicError::Validation(_))
        ),
        "越权写入本地前置拒（该私有歌单对 u2 不可见）"
    );
    assert!(
        playlists::list_tracks(&p, "u1", "p1")
            .await
            .unwrap()
            .is_empty(),
        "越权写不落本地行"
    );
    assert!(outbox_rows(&p).await.is_empty(), "越权写不入队");
    // remove 同按属主收敛：0 且不发在线请求。
    assert_eq!(
        remove_playlist_track(&client, &p, "p1", "t1")
            .await
            .unwrap(),
        0
    );
    assert!(outbox_rows(&p).await.is_empty());
}

/// 移除曲目：一次删全部同 trackId 行（2 行）+ outbox delete + 在线 204。
#[tokio::test]
async fn remove_playlist_track_deletes_all_duplicates() {
    let mut server = mockito::Server::new_async().await;
    server
        .mock("DELETE", "/api/music/playlists/p1/tracks/t1")
        .with_status(204)
        .expect(1)
        .create_async()
        .await;
    let client = logged_client(&server).await;
    let p = pool().await;
    playlists::upsert_playlists(&p, &[playlist_row("p1", "夜曲")])
        .await
        .unwrap();
    // 直接灌两行同曲目（绕过在线路径）。
    assert!(playlists::add_track(&p, "u1", "p1", "t1")
        .await
        .unwrap()
        .is_some());
    assert!(playlists::add_track(&p, "u1", "p1", "t1")
        .await
        .unwrap()
        .is_some());
    assert_eq!(
        remove_playlist_track(&client, &p, "p1", "t1")
            .await
            .unwrap(),
        2
    );
    assert!(list_playlist_tracks(&p, "u1", "p1")
        .await
        .unwrap()
        .is_empty());
    let entries = outbox_rows(&p).await;
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].2, "delete");
    // 本地无行 → 0 且不发在线请求（无第二条 mock 佐证）。
    assert_eq!(
        remove_playlist_track(&client, &p, "p1", "t1")
            .await
            .unwrap(),
        0
    );
    assert_eq!(outbox_rows(&p).await.len(), 1, "空删不再入队");
}

/// 收藏增删：本地累积 + outbox music_favorite 两实体；在线 ack/204 尽力而为。
#[tokio::test]
async fn favorites_write_local_first_with_outbox_entity() {
    let mut server = mockito::Server::new_async().await;
    server
        .mock("POST", "/api/music/favorites")
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(envelope(
            serde_json::json!({"favorited":true,"trackId":"t1"}),
        ))
        .expect(1)
        .create_async()
        .await;
    server
        .mock("DELETE", "/api/music/favorites/t1")
        .with_status(204)
        .expect(1)
        .create_async()
        .await;
    let client = logged_client(&server).await;
    let p = pool().await;
    let ack = add_favorite(&client, &p, "t1").await.unwrap();
    assert!(ack.favorited);
    let favs = favorites::list_by_user(&p, "u1").await.unwrap();
    assert_eq!(favs.len(), 1);
    assert_eq!(favs[0].track_id, "t1");
    let entries = outbox_rows(&p).await;
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].0, ENTITY_FAVORITE);
    assert_eq!(entries[0].2, "upsert");
    // 取消：本地删行 + outbox delete + 在线 204。
    assert_eq!(remove_favorite(&client, &p, "t1").await.unwrap(), 1);
    assert!(favorites::list_by_user(&p, "u1").await.unwrap().is_empty());
    let entries2 = outbox_rows(&p).await;
    assert_eq!(entries2.len(), 2);
    assert_eq!(entries2[1].0, ENTITY_FAVORITE);
    assert_eq!(entries2[1].2, "delete");
}

/// 收藏离线写：在线失败不阻断本地累积（favorites::add 已落库）。
#[tokio::test]
async fn add_favorite_offline_keeps_local_accumulation() {
    let server = mockito::Server::new_async().await; // 零 mock → 404
    let client = logged_client(&server).await;
    let p = pool().await;
    assert!(
        add_favorite(&client, &p, "t5").await.is_err(),
        "在线 ack 失败上抛"
    );
    assert_eq!(
        favorites::list_by_user(&p, "u1").await.unwrap().len(),
        1,
        "本地累积保留"
    );
    assert_eq!(outbox_rows(&p).await.len(), 1, "outbox 意图持久");
}

/// shared 家庭共建读口（本地列；服务端无 shared wire 字段）。
#[tokio::test]
async fn list_shared_reads_local_column() {
    let p = pool().await;
    let mut shared = playlist_row("ps", "家庭共建");
    shared.shared = true;
    playlists::upsert_playlists(&p, &[shared, playlist_row("p2", "私有")])
        .await
        .unwrap();
    let rows = list_shared(&p).await.unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].id, "ps");
}

/// §1.5 红线回归：tx 内镜像+outbox 原子性（人为插入失败→整体回滚）。
/// playlists upsert 触发 CHECK/冲突场景改用 delete 不存在行制造 tx 失败点验证：
/// 直接构造——enqueue 非法 op 触发 DB CHECK → 已写入的本地行同事务回滚不可见。
#[tokio::test]
async fn same_tx_rollback_hides_partial_state() {
    let p = pool().await;
    playlists::upsert_playlists(&p, &[playlist_row("p1", "夜曲")])
        .await
        .unwrap();
    // 手工复刻写路径：本地写 + 非法 op enqueue（DB CHECK 拒）→ 回滚。
    let mut tx = p.begin().await.unwrap();
    let row_id = playlists::add_track(&mut *tx, "u1", "p1", "t1")
        .await
        .unwrap()
        .expect("属主歌单应插得入");
    assert!(row_id > 0);
    // enqueue op='merge' 越界 → CHECK 拒收；随后 commit 必败（tx 已 poisoned）。
    let bad = db::enqueue(&mut *tx, ENTITY_PLAYLIST, "p1", "merge", None, 1, None).await;
    assert!(bad.is_err(), "非法 op 由 DB CHECK 拒收");
    drop(tx); // 未 commit → 回滚（连接归还池时丢弃）
              // 池上新起读：本地行不可见（tx 回滚），镜像行仍在此前已提交。
    let tracks = playlists::list_tracks(&p, "u1", "p1").await.unwrap();
    assert!(tracks.is_empty(), "未提交 tx 整体回滚");
    assert!(outbox_rows(&p).await.is_empty());
}

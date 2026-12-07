#![cfg(test)]
use super::dto::*;
#[allow(unused_imports)]
use super::*;
#[allow(unused_imports)]
use crate::client::{MusicClient, MusicError};
use crate::db::run_migrations;
#[allow(unused_imports)]
use crate::db::{
    albums::{self, AlbumRow},
    artists::{self, ArtistRow},
    favorites::{self, FavoriteRow},
    local::{self, ScanRun, ScanStateRow},
    tracks::{self, TrackRow},
};
#[allow(unused_imports)]
use hermitix_net::{Queue, UserInfo};
#[allow(unused_imports)]
use serde::{Deserialize, Serialize};
#[allow(unused_imports)]
use sqlx::SqlitePool;

#[allow(unused_imports)]
use super::*;

async fn pool() -> SqlitePool {
    let pool = crate::db::connect("sqlite::memory:").await.unwrap();
    run_migrations(&pool).await.unwrap();
    pool
}

/// mockito server + 已登录客户端（Bearer 由 TokenStore 注入，mock 不校验令牌；
/// user_id=u1 供 favorites 的 current_user_id 溯源）。
async fn logged_client(server: &mockito::Server) -> MusicClient {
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
                user_id: String::from("u1"),
                username: String::from("tester"),
                ..Default::default()
            }),
        )
        .await;
    client
}

/// Host 信封（net parse_host_envelope：成功 code="ok"，data=业务体）。
fn envelope(data: serde_json::Value) -> String {
    serde_json::json!({"code":"ok","message":"","traceId":"t-music","data":data}).to_string()
}

fn track_row(id: &str, title: &str) -> tracks::TrackRow {
    tracks::TrackRow {
        id: id.into(),
        album_id: "al1".into(),
        user_id: "u1".into(),
        object_key: format!("music/{id}.mp3"),
        file_size: Some(4096),
        title: title.into(),
        track_no: Some(1),
        format: "mp3".into(),
        duration_seconds: None,
        artist_name: Some("夜鹿".into()),
        album_name: Some("夜行".into()),
        rating: None,
        cover_key: None,
        created_at: Some("2026-10-01T00:00:00.000Z".into()),
        deleted: false,
        deleted_at: None,
    }
}

fn artist_dto_json(id: &str, name: &str) -> serde_json::Value {
    serde_json::json!({"id":id,"name":name,"createdAt":"2026-10-01T00:00:00.000Z"})
}

fn track_dto_json(id: &str, title: &str) -> serde_json::Value {
    serde_json::json!({
        "id":id,"albumId":"al1","userId":"u1","objectKey":format!("music/{id}.mp3"),
        "fileSize":4096,"title":title,"trackNo":1,"format":"mp3",
        "artistName":"夜鹿","albumName":"夜行","createdAt":"2026-10-01T00:00:00.000Z"
    })
}

/// 纯函数：validate_id 空白拒收 + trim 归一（本地前置收敛省必败往返）。
#[test]
fn validate_id_rejects_blank_and_trims() {
    assert_eq!(validate_id("  t9 ", "曲目").unwrap(), "t9");
    assert!(matches!(
        validate_id("   ", "曲目"),
        Err(MusicError::Validation(_))
    ));
    assert!(matches!(
        validate_id("", "曲目"),
        Err(MusicError::Validation(_))
    ));
}

/// DTO→镜像行：服务端投影列整体覆写；rating/cover_key/deleted 本地列保留既有值
/// （MUS-04/T-MUS-07/本地 tombstone 不被镜像刷新清除）。
#[test]
fn track_from_dto_preserves_local_columns() {
    let mut existing = track_row("t1", "旧标题");
    existing.rating = Some(4);
    existing.cover_key = Some("cover-t1".into());
    existing.deleted = true;
    let dto: TrackDto = serde_json::from_value(track_dto_json("t1", "新标题")).unwrap();
    let row = track_from_dto(&dto, Some(&existing));
    assert_eq!(row.title, "新标题", "服务端列覆写");
    assert_eq!(row.rating, Some(4), "rating 本地兜底列保留");
    assert_eq!(row.cover_key.as_deref(), Some("cover-t1"));
    assert!(row.deleted, "本地 tombstone 保留");
    assert!(row.deleted_at.is_none() || row.deleted_at == existing.deleted_at);
    // 无既有行时以 DTO 建行（本地列缺省）。
    let fresh = track_from_dto(&dto, None);
    assert_eq!(fresh.title, "新标题");
    assert!(fresh.rating.is_none());
    assert!(!fresh.deleted);
}

/// ArtistDto/AlbumDto → 镜像行同族口径（cover_key/deleted 本地列保留）。
#[test]
fn artist_and_album_from_dto_overwrite_server_columns() {
    let dto: ArtistDto = serde_json::from_value(artist_dto_json("a1", "夜鹿")).unwrap();
    let row = artist_from_dto(&dto, None);
    assert_eq!((row.id.as_str(), row.name.as_str()), ("a1", "夜鹿"));
    assert_eq!(row.created_at.as_deref(), Some("2026-10-01T00:00:00.000Z"));
    assert!(!row.deleted);
    let album: AlbumDto = serde_json::from_value(serde_json::json!({
        "id":"al1","artistId":"a1","name":"夜行","createdAt":null
    }))
    .unwrap();
    let arow = album_from_dto(&album, None);
    assert_eq!(
        (arow.artist_id.as_str(), arow.name.as_str()),
        ("a1", "夜行")
    );
}

/// 艺人镜像刷新 + 本地优先读：mock 回 2 条 → upsert 2；browse 先刷后读。
#[tokio::test]
async fn refresh_artists_upserts_and_browse_reads_local() {
    let mut server = mockito::Server::new_async().await;
    let m = server
        .mock("GET", "/api/music/artists")
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(envelope(serde_json::json!([
            artist_dto_json("a1", "夜鹿"),
            artist_dto_json("a2", "周迅")
        ])))
        .expect(2) // refresh_artists 一次 + browse_artists 内部再刷新一次
        .create_async()
        .await;
    let client = logged_client(&server).await;
    let p = pool().await;
    assert_eq!(refresh_artists(&client, &p).await.unwrap(), 2);
    let rows = browse_artists(&client, &p).await.unwrap();
    assert_eq!(rows.len(), 2);
    // ORDER BY name 走 SQLite BINARY 字节序（UTF-8：周 E591A8 < 夜 E5A49C），
    // 与音序/笔顺无关——db 仓储 doc 钉死「ORDER BY name=服务端口径」，此处断言执行态。
    assert_eq!(rows[0].name, "周迅");
    assert_eq!(rows[1].name, "夜鹿");
    m.assert_async().await;
}

/// 离线兜底：mock 404（刷新失败被跳过）→ browse 仍出本地快照，离线可读。
#[tokio::test]
async fn browse_artists_offline_falls_back_to_local() {
    let server = mockito::Server::new_async().await; // 零 mock → 任意请求 404
    let client = logged_client(&server).await;
    let p = pool().await;
    artists::upsert_artists(
        &p,
        &[artist_from_dto(
            &serde_json::from_value::<ArtistDto>(artist_dto_json("a1", "夜鹿")).unwrap(),
            None,
        )],
    )
    .await
    .unwrap();
    let rows = browse_artists(&client, &p).await.unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].name, "夜鹿");
}

/// 专辑浏览：空白 artist id 本地前置 Validation（不发请求）；正常路径落镜像读本地。
#[tokio::test]
async fn browse_albums_validates_id_then_reads() {
    let mut server = mockito::Server::new_async().await;
    let m = server
        .mock("GET", "/api/music/artists/a1/albums")
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(envelope(serde_json::json!([
            {"id":"al1","artistId":"a1","name":"夜行","createdAt":"2026-10-01T00:00:00.000Z"}
        ])))
        .expect(1)
        .create_async()
        .await;
    let client = logged_client(&server).await;
    let p = pool().await;
    assert!(matches!(
        browse_albums(&client, &p, "  ").await,
        Err(MusicError::Validation(_))
    ));
    let rows = browse_albums(&client, &p, "a1").await.unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].name, "夜行");
    m.assert_async().await;
}

/// q 检索滚动翻页：满批续翻、短批终止（无 total，D-TRACK-01 同款）；
/// 返回累计 DTO 条数；本地 search_local 直接读镜像。
#[tokio::test]
async fn search_scrolls_pages_until_short_batch() {
    let mut server = mockito::Server::new_async().await;
    let page1 = server
        .mock("GET", "/api/music/tracks")
        .match_query(mockito::Matcher::AllOf(vec![
            mockito::Matcher::UrlEncoded("offset".into(), "0".into()),
            mockito::Matcher::UrlEncoded("limit".into(), "2".into()),
        ]))
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(envelope(serde_json::json!({
            "items":[track_dto_json("t1","夜行"), track_dto_json("t2","夜灯")],
            "limit":2,"offset":0
        })))
        .expect(1)
        .create_async()
        .await;
    let page2 = server
        .mock("GET", "/api/music/tracks")
        .match_query(mockito::Matcher::AllOf(vec![
            mockito::Matcher::UrlEncoded("offset".into(), "2".into()),
            mockito::Matcher::UrlEncoded("limit".into(), "2".into()),
        ]))
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(envelope(serde_json::json!({
            "items":[track_dto_json("t3","白页")],
            "limit":2,"offset":2
        })))
        .expect(1)
        .create_async()
        .await;
    let client = logged_client(&server).await;
    let p = pool().await;
    assert_eq!(
        refresh_tracks_search_with(&client, &p, "夜", 2)
            .await
            .unwrap(),
        3
    );
    let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM music_track_cache")
        .fetch_one(&p)
        .await
        .unwrap();
    assert_eq!(n, 3);
    // 本地检索读口（离线亦可检索既有镜像；user_id 属主过滤 D-MUS-01）。
    let hits = search_local(&p, "u1", "夜", 10, 0).await.unwrap();
    assert_eq!(hits.len(), 2);
    page1.assert_async().await;
    page2.assert_async().await;
}

/// 收藏刷新：favoriteTime → music_favorites.favorited_at（缺省落本地 now 串）；
/// 清单联查曲目镜像；离线兜底仍出本地收藏。
#[tokio::test]
async fn favorites_refresh_and_list_with_offline_fallback() {
    let mut server = mockito::Server::new_async().await;
    let m = server
        .mock("GET", "/api/music/favorites")
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(envelope(serde_json::json!([
            {"id":"t1","albumId":"al1","userId":"u1","objectKey":"music/t1.mp3",
             "fileSize":4096,"title":"夜行","trackNo":1,"format":"mp3",
             "favoriteTime":"2026-11-01T09:00:00.000Z"}
        ])))
        .expect(1)
        .create_async()
        .await;
    let client = logged_client(&server).await;
    let p = pool().await;
    let views = list_favorites(&client, &p).await.unwrap();
    assert_eq!(views.len(), 1);
    assert_eq!(views[0].track.as_ref().unwrap().title, "夜行");
    assert_eq!(views[0].favorite.favorited_at, "2026-11-01T09:00:00.000Z");
    m.assert_async().await;

    // 离线：另起无 mock server（404）→ 刷新跳过，本地收藏行仍在。
    let offline = mockito::Server::new_async().await;
    let client2 = logged_client(&offline).await;
    let views2 = list_favorites(&client2, &p).await.unwrap();
    assert_eq!(views2.len(), 1);
    assert_eq!(views2[0].favorite.track_id, "t1");
    // RT-9：曲目镜像属主变更（服务端 ownership 转移）→ 联查走 visible 读口，
    // 他人曲目不越界带出（None=占位，UI 侧按 track_id 兜底展示）。
    sqlx::query("UPDATE music_track_cache SET user_id = 'u2' WHERE id = 't1'")
        .execute(&p)
        .await
        .unwrap();
    let views3 = list_favorites(&client2, &p).await.unwrap();
    assert_eq!(views3.len(), 1, "收藏行仍在（per-user  favorites 表）");
    assert!(
        views3[0].track.is_none(),
        "属主已转移的曲目不得联查带出内容"
    );
}

/// scan 同步回包 → 单行投影（running→idle+五计数）；失败回落 idle 不残留 running 假态。
#[tokio::test]
async fn scan_projects_state_and_recovers_on_failure() {
    let mut server = mockito::Server::new_async().await;
    let m = server
        .mock("POST", "/api/music/scan")
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(envelope(serde_json::json!({
            "prefix":"music/","objects":42,"added":7,"refreshed":3,"skipped":32
        })))
        .expect(1)
        .create_async()
        .await;
    let client = logged_client(&server).await;
    let p = pool().await;
    let result = scan(&client, &p, "music/").await.unwrap();
    assert_eq!((result.objects, result.added, result.skipped), (42, 7, 32));
    let state = read_scan_state(&p).await.unwrap().unwrap();
    assert_eq!(state.status, "idle");
    assert_eq!(state.last_objects, Some(42));
    assert_eq!(state.last_prefix.as_deref(), Some("music/"));
    m.assert_async().await;

    // 失败路径（500）→ Err 上抛 + 状态回落 idle（无残留 running）。
    let bad = server
        .mock("POST", "/api/music/scan")
        .with_status(500)
        .expect(1)
        .create_async()
        .await;
    assert!(scan(&client, &p, "music/").await.is_err());
    let state2 = read_scan_state(&p).await.unwrap().unwrap();
    assert_eq!(state2.status, "idle");
    bad.assert_async().await;
}

/// items 视图聚合读口：六列契约定型、排 deleted、updated_at 倒序 + id tiebreak；
/// get_item 含 tombstone 行供 UI 兜底。
#[tokio::test]
async fn items_view_lists_and_gets_including_tombstone() {
    let p = pool().await;
    tracks::upsert_tracks(&p, &[track_row("t1", "夜行"), track_row("t2", "夜灯")])
        .await
        .unwrap();
    let mut tomb = track_row("t3", "白页");
    tomb.deleted = true;
    tracks::upsert_tracks(&p, &[tomb]).await.unwrap();
    let rows = list_items(&p, 10, 0).await.unwrap();
    assert_eq!(rows.len(), 2, "排 deleted");
    assert!(rows.iter().all(|r| r.domain == "music"));
    assert_eq!(rows[0].cover_thumb_id, None);
    let single = get_item(&p, "t3").await.unwrap();
    assert!(single.unwrap().deleted, "tombstone 可读（UI 兜底）");
    assert!(get_item(&p, "nope").await.unwrap().is_none());
}

/// 收藏 upsert 幂等（PK 冲突静默）+ 倒序读（favorites::add 直接落库路径）。
#[tokio::test]
async fn favorites_repo_pk_conflict_is_silent() {
    let p = pool().await;
    assert_eq!(
        favorites::add(&p, "u1", "t1", "2026-11-01T00:00:00.000Z")
            .await
            .unwrap(),
        1
    );
    assert_eq!(
        favorites::add(&p, "u1", "t1", "2026-11-02T00:00:00.000Z")
            .await
            .unwrap(),
        0
    );
    // 跨用户同一曲目各一行（PK=user_id×track_id）。
    assert_eq!(
        favorites::add(&p, "u2", "t1", "2026-11-01T00:00:00.000Z")
            .await
            .unwrap(),
        1
    );
    let rows = favorites::list_by_user(&p, "u1").await.unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(local::read_scan_state(&p).await.unwrap(), None);
}

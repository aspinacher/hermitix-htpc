//! music.db 绿地集成红线冒烟（M6-a；03 卷 §4.3 迁移 0008）：迁移幂等 → 12 对象在册 →
//! 镜像全链（tracks upsert→list 分页→search→soft_delete / artists→albums 浏览树）→
//! 收藏幂等 → 歌单 D-MUS-03 重复入队+一次删全部 → LWW updated_at 单调 → scan_state 单行 →
//! play_queues/lyrics 本地兜底 → sync_outbox 状态机 → CHECK 闭集负例矩阵 → 完整性快检。
//! 口径：全表=缓存镜像/本地优先（服务端 MySQL+S3=唯一真相）；登记同步实体仅
//! music_playlist/music_favorite；无第二份 sync_state、schema_version 仅 'music' 单镜像行。

use hermitix_music::db::{
    albums::{get_album, list_albums_by_artist, upsert_albums, AlbumRow},
    artists::{get_artist, list_artists, upsert_artists, ArtistRow},
    connect, enqueue as outbox_enqueue,
    favorites::{add as favorite_add, is_favorite, list_by_user, remove as favorite_remove},
    get_schema_mirror, list_pending as outbox_list_pending,
    local::{
        load_lyrics, load_queue, read_scan_state, upsert_lyrics, upsert_queue, upsert_scan_state,
        LyricsRow, QueueRow, ScanRun, ScanStateRow,
    },
    mark_attempt as outbox_mark_attempt, mark_pushed as outbox_mark_pushed,
    playlists::{
        add_track, get_playlist, get_playlist_visible, list_playlists, list_shared_playlists,
        list_tracks as list_playlist_tracks, remove_track, rename_playlist, set_playlist_shared,
        soft_delete_playlist, upsert_playlists, PlaylistRow, PlaylistTrackRow,
    },
    quick_check, run_migrations, set_schema_mirror,
    tracks::{
        clamp_limit, clamp_offset, get_track, get_track_visible, list_by_album, list_by_artist,
        list_tracks, search_tracks, soft_delete, upsert_tracks, TrackRow,
    },
};

async fn pool() -> sqlx::SqlitePool {
    let pool = connect("sqlite::memory:").await.unwrap();
    run_migrations(&pool).await.unwrap();
    pool
}

fn track(id: &str, album: &str, title: &str, track_no: Option<i64>) -> TrackRow {
    track_as(id, "u1", album, title, track_no)
}

/// u2 属主曲目（RT-09 隔离断言：对 u1 读口全不可见）。
fn foreign_track() -> TrackRow {
    track_as("o1", "u2", "al1", "夜风", None)
}

fn track_as(id: &str, user_id: &str, album: &str, title: &str, track_no: Option<i64>) -> TrackRow {
    TrackRow {
        id: id.into(),
        album_id: album.into(),
        user_id: user_id.into(),
        object_key: format!("music/{id}.flac"),
        file_size: Some(8192),
        title: title.into(),
        track_no,
        format: "flac".into(),
        duration_seconds: None,
        artist_name: Some("夜鹿".into()),
        album_name: Some("星光".into()),
        rating: Some(5),
        cover_key: Some(format!("music/cover-{id}.jpg")),
        created_at: Some("2026-10-01T00:00:00.000Z".into()),
        deleted: false,
        deleted_at: None,
    }
}

#[tokio::test]
async fn music_db_greenfield_smoke() {
    let pool = pool().await;

    // 幂等 + PRAGMA user_version 置位（权威=1，全局台账 0008）+ schema 镜像固定 'music'。
    run_migrations(&pool).await.unwrap();
    let uv: i64 = sqlx::query_scalar("PRAGMA user_version")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(uv, 1);
    let (db, version) = get_schema_mirror(&pool).await.unwrap().unwrap();
    assert_eq!(db, "music");
    assert_eq!(version, 1);

    // ====== 镜像全链：tracks upsert→list 分页→by_album→search→soft_delete ======
    let tracks = vec![
        track("t1", "al1", "夜行", Some(2)),
        track("t2", "al1", "黎明", None),
        track("t3", "al2", "夜灯", Some(1)),
    ];
    assert_eq!(upsert_tracks(&pool, &tracks).await.unwrap(), 3);
    assert_eq!(upsert_tracks(&pool, &tracks).await.unwrap(), 3);
    assert_eq!(upsert_tracks(&pool, &[]).await.unwrap(), 0);
    let read = get_track(&pool, "t1").await.unwrap().expect("应读到");
    assert_eq!(read, tracks[0], "全列回读一致");
    assert!(get_track(&pool, "nope").await.unwrap().is_none());
    assert_eq!(list_tracks(&pool, "u1", 2, 0).await.unwrap().len(), 2);
    assert_eq!(list_tracks(&pool, "u1", 2, 2).await.unwrap().len(), 1);
    assert_eq!(list_by_album(&pool, "u1", "al1").await.unwrap().len(), 2);
    assert_eq!(list_by_artist(&pool, "u1", "夜鹿").await.unwrap().len(), 3);
    assert_eq!(
        search_tracks(&pool, "u1", "夜", 10, 0).await.unwrap().len(),
        2
    );
    assert_eq!(clamp_limit(0), 50);
    assert_eq!(clamp_limit(501), 500);
    assert_eq!(clamp_offset(-1), 0);
    // soft_delete：列表/search/album 排除，get 仍可见（tombstone）。
    assert_eq!(soft_delete(&pool, "u1", "t1").await.unwrap(), 1);
    assert_eq!(soft_delete(&pool, "u1", "t1").await.unwrap(), 0);
    assert_eq!(list_tracks(&pool, "u1", 10, 0).await.unwrap().len(), 2);
    assert_eq!(
        search_tracks(&pool, "u1", "夜", 10, 0).await.unwrap().len(),
        1
    );
    assert!(get_track(&pool, "t1").await.unwrap().unwrap().deleted);
    // RT-09：他人曲目对 u1 读口全不可见（list/by_album/search/visible/soft_delete 越权 0）。
    upsert_tracks(&pool, &[foreign_track()]).await.unwrap();
    assert_eq!(list_tracks(&pool, "u1", 10, 0).await.unwrap().len(), 2);
    assert_eq!(
        search_tracks(&pool, "u1", "夜", 10, 0).await.unwrap().len(),
        1
    );
    assert_eq!(list_by_album(&pool, "u1", "al1").await.unwrap().len(), 1);
    assert!(get_track_visible(&pool, "u1", "o1")
        .await
        .unwrap()
        .is_none());
    assert!(get_track_visible(&pool, "u2", "o1")
        .await
        .unwrap()
        .is_some());
    assert_eq!(
        soft_delete(&pool, "u1", "o1").await.unwrap(),
        0,
        "越权 tombstone 不得发生"
    );

    // 浏览树：artists→albums→tracks（极简镜像 + ORDER BY name）。
    upsert_artists(
        &pool,
        &[
            ArtistRow {
                id: "ar1".into(),
                name: "夜鹿".into(),
                cover_key: Some("music/cover-ar1.jpg".into()),
                created_at: Some("2026-10-01T00:00:00.000Z".into()),
                deleted: false,
                deleted_at: None,
            },
            ArtistRow {
                id: "ar2".into(),
                name: "Aimer".into(),
                cover_key: None,
                created_at: None,
                deleted: false,
                deleted_at: None,
            },
        ],
    )
    .await
    .unwrap();
    upsert_albums(
        &pool,
        &[AlbumRow {
            id: "al1".into(),
            artist_id: "ar1".into(),
            name: "星光".into(),
            cover_key: None,
            created_at: None,
            deleted: false,
            deleted_at: None,
        }],
    )
    .await
    .unwrap();
    let artists = list_artists(&pool).await.unwrap();
    assert_eq!(
        artists.iter().map(|a| a.name.as_str()).collect::<Vec<_>>(),
        vec!["Aimer", "夜鹿"],
        "ORDER BY name"
    );
    assert_eq!(
        get_artist(&pool, "ar1").await.unwrap().unwrap().name,
        "夜鹿"
    );
    assert_eq!(list_albums_by_artist(&pool, "ar1").await.unwrap().len(), 1);
    assert_eq!(
        get_album(&pool, "al1").await.unwrap().unwrap().artist_id,
        "ar1"
    );
    assert!(list_albums_by_artist(&pool, "ar2")
        .await
        .unwrap()
        .is_empty());

    // items 视图六列契约（COM-04/COM-11；domain='music'、cover_thumb_id←cover_key）。
    let item: (String, String, String, Option<String>, String, bool) = sqlx::query_as(
        "SELECT id, title, domain, cover_thumb_id, updated_at, deleted FROM items WHERE id = ?",
    )
    .bind("t2")
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(item.0, "t2");
    assert_eq!(item.1, "黎明");
    assert_eq!(item.2, "music");
    assert_eq!(item.3.as_deref(), Some("music/cover-t2.jpg"));
    assert!(!item.5);

    // ====== 收藏幂等（PK 冲突静默）+ 倒序 + remove ======
    assert!(!is_favorite(&pool, "u1", "t2").await.unwrap());
    assert_eq!(
        favorite_add(&pool, "u1", "t2", "2026-11-01T10:00:00.000Z")
            .await
            .unwrap(),
        1
    );
    assert_eq!(
        favorite_add(&pool, "u1", "t2", "2026-11-01T11:00:00.000Z")
            .await
            .unwrap(),
        0,
        "重复收藏静默（countByUser 判重幂等）"
    );
    assert!(is_favorite(&pool, "u1", "t2").await.unwrap());
    assert_eq!(
        favorite_add(&pool, "u1", "t3", "2026-11-01T12:00:00.000Z")
            .await
            .unwrap(),
        1
    );
    let favs = list_by_user(&pool, "u1").await.unwrap();
    assert_eq!(
        favs.iter().map(|f| f.track_id.as_str()).collect::<Vec<_>>(),
        vec!["t3", "t2"],
        "favorited_at 倒序"
    );
    assert_eq!(favorite_remove(&pool, "u1", "t3").await.unwrap(), 1);
    assert_eq!(favorite_remove(&pool, "u1", "t3").await.unwrap(), 0);
    assert_eq!(list_by_user(&pool, "u1").await.unwrap().len(), 1);

    // ====== 歌单 LWW + D-MUS-03 重复入队 + 一次删全部 ======
    upsert_playlists(
        &pool,
        &[PlaylistRow {
            id: "p1".into(),
            user_id: "u1".into(),
            name: "夜跑".into(),
            shared: false,
            created_at: Some("2026-10-01T00:00:00.000Z".into()),
            deleted: false,
            deleted_at: None,
        }],
    )
    .await
    .unwrap();
    let before: String =
        sqlx::query_scalar("SELECT updated_at FROM music_playlists WHERE id = 'p1'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(
        rename_playlist(&pool, "u1", "p1", "夜跑二号")
            .await
            .unwrap(),
        1
    );
    let after: String =
        sqlx::query_scalar("SELECT updated_at FROM music_playlists WHERE id = 'p1'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(after >= before, "LWW updated_at 单调不减");
    assert_eq!(
        set_playlist_shared(&pool, "u1", "p1", true).await.unwrap(),
        1
    );
    assert_eq!(list_shared_playlists(&pool).await.unwrap().len(), 1);
    assert_eq!(list_playlists(&pool, "u1").await.unwrap().len(), 1);
    // D-MUS-03：同一曲目两次入队 → 两行共存（无唯一索引忠实镜像）；一次删全部。
    let r1 = add_track(&pool, "u1", "p1", "t2")
        .await
        .unwrap()
        .expect("属主歌单应插得入");
    let r2 = add_track(&pool, "u1", "p1", "t3")
        .await
        .unwrap()
        .expect("属主歌单应插得入");
    let r3 = add_track(&pool, "u1", "p1", "t2")
        .await
        .unwrap()
        .expect("属主歌单应插得入");
    assert!(r1 < r2 && r2 < r3);
    let rows: Vec<PlaylistTrackRow> = list_playlist_tracks(&pool, "u1", "p1").await.unwrap();
    assert_eq!(rows.len(), 3, "重复曲目各自占位");
    assert_eq!(
        rows.iter().map(|r| r.position).collect::<Vec<_>>(),
        vec![1, 2, 3],
        "position=max+1 从 1 递增"
    );
    assert_eq!(
        remove_track(&pool, "u1", "p1", "t2").await.unwrap(),
        2,
        "一次删全部同曲目行"
    );
    assert_eq!(
        list_playlist_tracks(&pool, "u1", "p1").await.unwrap().len(),
        1
    );
    assert_eq!(soft_delete_playlist(&pool, "u1", "p1").await.unwrap(), 1);
    assert!(list_playlists(&pool, "u1").await.unwrap().is_empty());
    assert!(get_playlist(&pool, "p1").await.unwrap().unwrap().deleted);

    // ====== RT-09：歌单属主隔离（u2 私有 po / u2 共建 ps） ======
    upsert_playlists(
        &pool,
        &[
            PlaylistRow {
                id: "po".into(),
                user_id: "u2".into(),
                name: "他人私有".into(),
                shared: false,
                created_at: None,
                deleted: false,
                deleted_at: None,
            },
            PlaylistRow {
                id: "ps".into(),
                user_id: "u2".into(),
                name: "家庭共建".into(),
                shared: true,
                created_at: None,
                deleted: false,
                deleted_at: None,
            },
        ],
    )
    .await
    .unwrap();
    // u1 对他人私有歌单：写口全 0 + visible None + 曲目读口空。
    assert_eq!(rename_playlist(&pool, "u1", "po", "x").await.unwrap(), 0);
    assert_eq!(
        set_playlist_shared(&pool, "u1", "po", true).await.unwrap(),
        0
    );
    assert_eq!(soft_delete_playlist(&pool, "u1", "po").await.unwrap(), 0);
    assert!(get_playlist_visible(&pool, "u1", "po")
        .await
        .unwrap()
        .is_none());
    assert!(get_playlist_visible(&pool, "u2", "po")
        .await
        .unwrap()
        .is_some());
    assert!(add_track(&pool, "u1", "po", "t1").await.unwrap().is_none());
    assert_eq!(remove_track(&pool, "u1", "po", "t1").await.unwrap(), 0);
    assert!(list_playlist_tracks(&pool, "u1", "po")
        .await
        .unwrap()
        .is_empty());
    // 共建面放行（MUS-24 设计内跨用户语义）：u1 可写、双方可读。
    assert!(add_track(&pool, "u1", "ps", "t1").await.unwrap().is_some());
    assert_eq!(
        list_playlist_tracks(&pool, "u1", "ps").await.unwrap().len(),
        1
    );
    assert_eq!(
        list_playlist_tracks(&pool, "u2", "ps").await.unwrap().len(),
        1
    );

    // ====== 本地三表：play_queues 快照 / lyrics 兜底 / scan_state 单行 ======
    let q = upsert_queue(&pool, "local", Some("[\"t2\",\"t3\"]"), 1)
        .await
        .unwrap();
    assert_eq!(q, 1);
    let loaded: QueueRow = load_queue(&pool, "local").await.unwrap().unwrap();
    assert_eq!(loaded.items_json.as_deref(), Some("[\"t2\",\"t3\"]"));
    assert_eq!(loaded.current_index, 1);
    assert_eq!(
        upsert_queue(&pool, "local", Some("[\"t3\"]"), 0)
            .await
            .unwrap(),
        1
    );
    let lyr: LyricsRow = {
        upsert_lyrics(&pool, "t2", "sidecar", Some("[00:01]夜"), Some(-100))
            .await
            .unwrap();
        load_lyrics(&pool, "t2").await.unwrap().unwrap()
    };
    assert_eq!(lyr.source, "sidecar");
    assert_eq!(lyr.lrc_text.as_deref(), Some("[00:01]夜"));
    assert_eq!(lyr.offset_ms, Some(-100));
    let run = ScanRun {
        status: "running".into(),
        last_prefix: Some("music://lib".into()),
        last_objects: Some(128),
        last_added: Some(9),
        last_refreshed: Some(4),
        last_skipped: Some(115),
    };
    assert_eq!(upsert_scan_state(&pool, &run).await.unwrap(), 1);
    let st: ScanStateRow = read_scan_state(&pool).await.unwrap().unwrap();
    assert_eq!(st.status, "running");
    assert_eq!(st.last_objects, Some(128));
    assert_eq!(st.last_added, Some(9));
    assert_eq!(st.last_refreshed, Some(4));
    assert_eq!(st.last_skipped, Some(115));
    // 单行第二行插入被拒（CHECK(id = 1)）。
    let second: Result<i64, _> = sqlx::query_scalar(
        "INSERT INTO music_scan_state(id, status) VALUES(2, 'idle') RETURNING id",
    )
    .fetch_one(&pool)
    .await;
    assert!(second.is_err(), "scan_state 单行约束：第二行插入必须被拒");
    let scan_rows: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM music_scan_state")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(scan_rows, 1);
    // 同步返回计数后回落 idle（幂等覆写同单行）。
    let idle = ScanRun {
        status: "idle".into(),
        last_prefix: None,
        last_objects: None,
        last_added: None,
        last_refreshed: None,
        last_skipped: None,
    };
    assert_eq!(upsert_scan_state(&pool, &idle).await.unwrap(), 1);
    assert_eq!(
        read_scan_state(&pool).await.unwrap().unwrap().status,
        "idle"
    );

    // ====== sync_outbox 状态机：enqueue→list_pending→mark_pushed/mark_attempt ======
    let o1 = outbox_enqueue(
        &pool,
        "music_playlist",
        "p1",
        "upsert",
        Some("{\"name\":\"夜跑二号\"}"),
        1,
        Some(0),
    )
    .await
    .unwrap();
    let o2 = outbox_enqueue(&pool, "music_favorite", "u1:t2", "delete", None, 2, None)
        .await
        .unwrap();
    assert!(o1 < o2);
    let pending = outbox_list_pending(&pool, 10).await.unwrap();
    assert_eq!(pending.len(), 2);
    assert_eq!(pending[0].entity_type, "music_playlist");
    assert_eq!(pending[1].op, "delete");
    assert_eq!(pending[1].payload, None);
    assert_eq!(outbox_mark_pushed(&pool, &[o1]).await.unwrap(), 1);
    assert_eq!(outbox_mark_pushed(&pool, &[o1]).await.unwrap(), 0);
    assert_eq!(outbox_mark_pushed(&pool, &[]).await.unwrap(), 0);
    assert_eq!(outbox_list_pending(&pool, 10).await.unwrap().len(), 1);
    assert_eq!(outbox_mark_attempt(&pool, o2, "timeout").await.unwrap(), 1);
    assert_eq!(outbox_list_pending(&pool, 10).await.unwrap()[0].attempts, 1);

    assert_eq!(quick_check(&pool).await.unwrap(), "ok");
}

/// 12 对象逐名在册 + 反向断言：items 是视图、无 sync_state 第二份、schema_version 仅 'music' 单行。
#[tokio::test]
async fn music_db_table_roster_with_reverse_assertions() {
    let pool = pool().await;
    let names = [
        "music_track_cache",
        "music_artist_cache",
        "music_album_cache",
        "music_favorites",
        "music_playlists",
        "music_playlist_tracks",
        "music_play_queues",
        "lyrics_cache",
        "music_scan_state",
        "sync_outbox",
        "schema_version",
    ];
    for name in names {
        let n: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?",
        )
        .bind(name)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(n, 1, "表 {name} 应在册");
    }
    // items 视图六列契约（COM-04/COM-11）。
    let view_type: String =
        sqlx::query_scalar("SELECT type FROM sqlite_master WHERE name = 'items'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(view_type, "view");
    let view_sql: String = sqlx::query_scalar("SELECT sql FROM sqlite_master WHERE name = 'items'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert!(
        view_sql.contains("cover_key AS cover_thumb_id"),
        "六列契约定型"
    );
    assert!(view_sql.contains("'music' AS domain"));
    // 反向 1：不建第二份 sync_state（同步游标归 meta.db scope='music'）。
    let sync_state: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'sync_state'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(sync_state, 0);
    // 反向 2：schema_version 仅 'music' 单镜像行（无第二库名行）。
    let sv: Vec<(String, i64)> = sqlx::query_as("SELECT db_name, version FROM schema_version")
        .fetch_all(&pool)
        .await
        .unwrap();
    assert_eq!(sv, vec![("music".to_string(), 1)]);
    // 反向 3：music_playlist_tracks 不建 (playlist_id,track_id) 唯一索引（D-MUS-03 忠实镜像）。
    let uq: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'index' AND sql LIKE '%UNIQUE%' \
         AND tbl_name = 'music_playlist_tracks'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(uq, 0);
    // idx_music_plt_track 非唯一（服务「一次删全部同曲目行」删除语义）。
    let plt_track: String =
        sqlx::query_scalar("SELECT sql FROM sqlite_master WHERE name = 'idx_music_plt_track'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(plt_track.starts_with("CREATE INDEX"), "非唯一索引");
    assert_eq!(quick_check(&pool).await.unwrap(), "ok");
}

/// CHECK 闭集负例矩阵：op/source/scan status 越界拒 + favorites PK 冲突语义 +
/// scan_state 单行拒第二行；拒绝均不损伤库（quick_check ok）。
#[tokio::test]
async fn music_db_greenfield_negative() {
    let pool = pool().await;

    // 负例 1：outbox op 非 {upsert,delete} 闭集。
    assert!(
        outbox_enqueue(&pool, "music_playlist", "p9", "merge", None, 1, None)
            .await
            .is_err()
    );

    // 负例 2：lyrics source 非 {embedded,sidecar} 闭集。
    assert!(upsert_lyrics(&pool, "t9", "net", None, None).await.is_err());

    // 负例 3：scan status 非 {idle,running} 闭集。
    let bad_scan = ScanRun {
        status: "paused".into(),
        last_prefix: None,
        last_objects: None,
        last_added: None,
        last_refreshed: None,
        last_skipped: None,
    };
    assert!(upsert_scan_state(&pool, &bad_scan).await.is_err());

    // 负例 4：scan_state 单行约束（id=2 被 CHECK(id = 1) 拒）。
    let second: Result<i64, _> = sqlx::query_scalar(
        "INSERT INTO music_scan_state(id, status) VALUES(2, 'idle') RETURNING id",
    )
    .fetch_one(&pool)
    .await;
    assert!(second.is_err());

    // 负例 5：rating 本地兜底列越界语义由仓储层约定 0~5（DB 不开 CHECK，服务端实体无该字段）；
    // 本批仅钉死「列存在且可空」+ 不入 outbox：手写越界值可落盘（不造假约束），负例改由
    // 业务层 M6-c 收敛，此处断言列可空与不同步语义（表结构承接）。
    let probe = TrackRow {
        id: "probe".into(),
        album_id: "al".into(),
        user_id: "u1".into(),
        object_key: "music/probe.flac".into(),
        file_size: None,
        title: "探针".into(),
        track_no: None,
        format: "flac".into(),
        duration_seconds: None,
        artist_name: None,
        album_name: None,
        rating: None,
        cover_key: None,
        created_at: None,
        deleted: false,
        deleted_at: None,
    };
    assert_eq!(upsert_tracks(&pool, &[probe]).await.unwrap(), 1);

    // favorites PK(user_id,track_id) 冲突：add 静默返 0（仓储语义，非报错）。
    assert_eq!(
        favorite_add(&pool, "u1", "t1", "2026-11-01T10:00:00.000Z")
            .await
            .unwrap(),
        1
    );
    assert_eq!(
        favorite_add(&pool, "u1", "t1", "2026-11-01T10:00:00.000Z")
            .await
            .unwrap(),
        0
    );

    // 拒绝不损伤库。
    assert_eq!(quick_check(&pool).await.unwrap(), "ok");
}

/// schema_version 可读镜像固定 'music' + set 覆写 + user_version 权威不动。
#[tokio::test]
async fn music_db_schema_mirror_and_quick_check() {
    let pool = pool().await;
    let (db, version) = get_schema_mirror(&pool).await.unwrap().unwrap();
    assert_eq!(db, "music");
    assert_eq!(version, 1);
    set_schema_mirror(&pool, 9, "smoke override").await.unwrap();
    assert_eq!(get_schema_mirror(&pool).await.unwrap().unwrap().1, 9);
    set_schema_mirror(&pool, 1, "music 0001_init")
        .await
        .unwrap();
    let uv: i64 = sqlx::query_scalar("PRAGMA user_version")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(
        uv, 1,
        "PRAGMA user_version 为权威，set_schema_mirror 不动它"
    );
    assert_eq!(quick_check(&pool).await.unwrap(), "ok");
}

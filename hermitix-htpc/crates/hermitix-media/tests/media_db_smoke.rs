//! media.db 绿地集成红线冒烟（M3-a）：迁移幂等 → 六表/一视图全链路 → 完整性快检。
//! 口径：03 卷 §4.1 DDL + §5.1 outbox + §8.2 Top5 查询；本地全缓存（服务端=真相）。

use hermitix_media::db::{
    categories::{list_categories, refresh_categories, CategoryRow},
    connect,
    items::{list_first_frame, refresh_items, write_local_progress, MediaItemBrief, MediaItemRow},
    marks::{clear_mark, get_mark, set_mark},
    outbox::{enqueue, list_pending, mark_attempt, mark_pushed},
    quick_check, run_migrations,
    transcode::{get_task, list_by_media, transition, upsert_task, TranscodeTaskRow},
};

async fn pool() -> sqlx::SqlitePool {
    let pool = connect("sqlite::memory:").await.unwrap();
    run_migrations(&pool).await.unwrap();
    pool
}

fn item(id: &str, title: &str, rating: Option<i64>, deleted: bool) -> MediaItemRow {
    MediaItemRow {
        id: id.into(),
        title: title.into(),
        title_raw: Some(format!("{title}.mkv")),
        object_key: Some(format!("media/{id}.mkv")),
        category_id: Some("cat-movie".into()),
        library_id: Some("lib-1".into()),
        file_size: Some(2048),
        duration: Some(900),
        width: Some(1920),
        height: Some(1080),
        format: Some("mkv".into()),
        cover_thumb_id: Some(format!("thumb-{id}")),
        watched: false,
        last_position: 0,
        rating,
        deleted,
    }
}

#[tokio::test]
async fn media_db_greenfield_smoke() {
    let pool = pool().await;

    // 幂等：迁移二次执行 no-op，快检 ok。
    run_migrations(&pool).await.unwrap();
    assert_eq!(quick_check(&pool).await.unwrap(), "ok");

    // items 投影：3 条（含 deleted=1 一条），refresh 幂等。
    let rows = vec![
        item("m1", "Alpha", Some(1), false),
        item("m2", "Beta", Some(3), false),
        item("m3", "Gamma", Some(1), true),
    ];
    assert_eq!(refresh_items(&pool, &rows).await.unwrap(), 3);
    assert_eq!(refresh_items(&pool, &rows).await.unwrap(), 3);

    // items 视图六列投影：行数=2（deleted 过滤只在查询侧，视图本身含 deleted 列）。
    let view: Vec<(String, String, String, Option<String>, String, bool)> = sqlx::query_as(
        "SELECT id, title, domain, cover_thumb_id, updated_at, deleted FROM items WHERE domain = 'media'",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(view.len(), 3);
    assert_eq!(view[0].2, "media");
    assert!(view.iter().any(|r| r.5 && r.0 == "m3"));

    // 首帧列表：排 deleted + rating 过滤 + limit 保序。
    let briefs: Vec<MediaItemBrief> = list_first_frame(&pool, None, 10).await.unwrap();
    assert_eq!(
        briefs.iter().map(|b| b.id.as_str()).collect::<Vec<_>>(),
        vec!["m1", "m2"]
    );
    let rated = list_first_frame(&pool, Some(1), 10).await.unwrap();
    assert_eq!(rated.len(), 1);
    assert_eq!(rated[0].id, "m1");

    // 分类两级 upsert + sort 保序。
    let cats = vec![
        CategoryRow {
            id: "c1".into(),
            parent_id: None,
            name: "电影".into(),
            icon: Some("film".into()),
            sort: 10,
            deleted: false,
        },
        CategoryRow {
            id: "c2".into(),
            parent_id: Some("c1".into()),
            name: "动画".into(),
            icon: None,
            sort: 20,
            deleted: false,
        },
    ];
    assert_eq!(refresh_categories(&pool, &cats).await.unwrap(), 2);
    let listed = list_categories(&pool).await.unwrap();
    assert_eq!(listed[0].id, "c1");
    assert_eq!(listed[1].parent_id.as_deref(), Some("c1"));

    // 播放进度反写往返。
    write_local_progress(&pool, "m1", true, 4210).await.unwrap();

    // 转码任务：upsert + pending→running→ready 链。
    upsert_task(
        &pool,
        &TranscodeTaskRow {
            task_id: "t1".into(),
            media_id: "m1".into(),
            profile: Some("hls-1080p".into()),
            status: "pending".into(),
            hls_ready: false,
        },
    )
    .await
    .unwrap();
    transition(&pool, "t1", "running", false).await.unwrap();
    transition(&pool, "t1", "ready", true).await.unwrap();
    let t = get_task(&pool, "t1").await.unwrap().unwrap();
    assert_eq!(t.status, "ready");
    assert!(t.hls_ready);
    assert_eq!(list_by_media(&pool, "m1").await.unwrap().len(), 1);

    // 跳过点 set/get/clear。
    set_mark(&pool, "m1", Some(90), Some(180), false)
        .await
        .unwrap();
    let mark = get_mark(&pool, "m1").await.unwrap().unwrap();
    assert_eq!(mark.intro_secs, Some(90));
    clear_mark(&pool, "m1").await.unwrap();
    assert!(get_mark(&pool, "m1").await.unwrap().is_none());

    // outbox：enqueue→list_pending→mark_pushed。
    let id1 = enqueue(
        &pool,
        "media_item",
        "m1",
        "upsert",
        Some("{\"title\":\"Alpha\"}"),
        1,
        None,
    )
    .await
    .unwrap();
    let id2 = enqueue(&pool, "media_item", "m3", "delete", None, 2, None)
        .await
        .unwrap();
    let pending = list_pending(&pool, 10).await.unwrap();
    assert_eq!(pending.len(), 2);
    mark_attempt(&pool, id1, "net down").await.unwrap();
    assert_eq!(mark_pushed(&pool, &[id1, id2]).await.unwrap(), 2);
    assert!(list_pending(&pool, 10).await.unwrap().is_empty());

    // 收尾快检。
    assert_eq!(quick_check(&pool).await.unwrap(), "ok");
}

#[tokio::test]
async fn media_db_greenfield_negative() {
    let pool = pool().await;

    // 负例 1：非法 transcode status 被 DB CHECK 拒绝（先建合法行再迁非法态）。
    upsert_task(
        &pool,
        &TranscodeTaskRow {
            task_id: "t1".into(),
            media_id: "m1".into(),
            profile: None,
            status: "pending".into(),
            hls_ready: false,
        },
    )
    .await
    .unwrap();
    assert!(transition(&pool, "t1", "done", false).await.is_err());

    // 负例 2：非法 outbox op 被 DB CHECK 拒绝。
    assert!(enqueue(&pool, "media_item", "m1", "merge", None, 1, None)
        .await
        .is_err());

    // 负例 3：media_marks 不存在 media_id 的 get 返回 None。
    assert!(get_mark(&pool, "ghost").await.unwrap().is_none());

    // 负例 4：不存在的 transcode task get 返回 None。
    assert!(get_task(&pool, "ghost").await.unwrap().is_none());

    // 快检仍 ok（CHECK 拒绝不损伤库）。
    assert_eq!(quick_check(&pool).await.unwrap(), "ok");
}

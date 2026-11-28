//! vision.db 绿地集成红线冒烟（M4-a）：迁移幂等 → 六表/一视图/两差异列族全链路 → 完整性快检。
//! 口径：03 卷 §4.2 DDL（photos EXIF 六列 + 软删三列 / vision_uploads 队列 / items 视图）
//! + db-02 §3.3 六表 + §5.1 sync_outbox 零生产者（表在即可）；本地全缓存（服务端=真相）。

use hermitix_vision::db::{
    albums::{upsert_albums, AlbumRow},
    annotations::{insert_annotation, list_by_photo as list_annotations},
    categories::{link_category, upsert_categories, CategoryRow},
    connect, get_schema_mirror,
    photos::{
        get_photo, list_taken_dates, list_timeline, purge_expired, restore, set_favorite,
        soft_delete, update_exif, upsert_photos, ExifWrite, PhotoRow,
    },
    quick_check, run_migrations, set_schema_mirror,
    tags::{link_tag, upsert_tags, TagRow},
    uploads::{enqueue_upload, get_upload, list_by_status, transition_upload, UploadRow},
};

async fn pool() -> sqlx::SqlitePool {
    let pool = connect("sqlite::memory:").await.unwrap();
    run_migrations(&pool).await.unwrap();
    pool
}

fn photo(id: &str, taken_at: &str, description: Option<&str>) -> PhotoRow {
    PhotoRow {
        id: id.into(),
        object_key: Some(format!("vision/{id}.jpg")),
        file_size: Some(4096),
        width: Some(4032),
        height: Some(3024),
        format: Some("jpg".into()),
        taken_at: Some(taken_at.into()),
        thumb_key: Some(format!("thumb-{id}")),
        categories_csv: Some(";;c1|风景".into()),
        anno_count: 1,
        tags_csv: Some("海边;;家庭".into()),
        camera: Some("Sony A7IV".into()),
        lens: Some("FE 24-70mm".into()),
        iso: Some(200),
        aperture: Some("f/4.0".into()),
        shutter: Some("1/500".into()),
        gps: Some("31.23,121.47".into()),
        favorite: false,
        album_id: Some("alb-1".into()),
        description: description.map(Into::into),
        deleted: false,
        deleted_at: None,
        purge_after: None,
    }
}

#[tokio::test]
async fn vision_db_greenfield_smoke() {
    let pool = pool().await;

    // 幂等：迁移二次执行 no-op；user_version=1；schema_version 镜像 roundtrip。
    run_migrations(&pool).await.unwrap();
    let uv: i64 = sqlx::query_scalar("PRAGMA user_version")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(uv, 1);
    let (db, version) = get_schema_mirror(&pool).await.unwrap().unwrap();
    assert_eq!(db, "vision");
    assert_eq!(version, 1);
    set_schema_mirror(&pool, 9, "smoke override").await.unwrap();
    assert_eq!(get_schema_mirror(&pool).await.unwrap().unwrap().1, 9);
    set_schema_mirror(&pool, 1, "vision 0001_init")
        .await
        .unwrap();
    assert_eq!(quick_check(&pool).await.unwrap(), "ok");

    // photos 投影：3 条（含 EXIF 六列全量），refresh 幂等。
    let rows = vec![
        photo("p1", "2026-11-01T10:00:00.000Z", Some("外滩夜景")),
        photo("p2", "2026-11-01T18:00:00.000Z", None),
        photo("p3", "2026-10-31T09:00:00.000Z", Some("旧照")),
    ];
    assert_eq!(upsert_photos(&pool, &rows).await.unwrap(), 3);
    assert_eq!(upsert_photos(&pool, &rows).await.unwrap(), 3);

    // EXIF 六列完整回读（T-VIS-04：客户端本地解析值）。
    let read = get_photo(&pool, "p1").await.unwrap().unwrap();
    assert_eq!(read.camera.as_deref(), Some("Sony A7IV"));
    assert_eq!(read.gps.as_deref(), Some("31.23,121.47"));
    assert_eq!(read.iso, Some(200));
    update_exif(
        &pool,
        "p1",
        &ExifWrite {
            camera: Some("Fuji X100V".into()),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let read = get_photo(&pool, "p1").await.unwrap().unwrap();
    assert_eq!(read.camera.as_deref(), Some("Fuji X100V"));
    assert!(read.lens.is_none());

    // 时间线：置顶优先 + 拍摄时间倒序；日期清单按日 DISTINCT。
    set_favorite(&pool, "p3", true).await.unwrap();
    let timeline = list_timeline(&pool, 10, 0).await.unwrap();
    assert_eq!(
        timeline.iter().map(|b| b.id.as_str()).collect::<Vec<_>>(),
        vec!["p3", "p2", "p1"]
    );
    assert_eq!(list_timeline(&pool, 2, 1).await.unwrap().len(), 2);
    assert_eq!(
        list_taken_dates(&pool).await.unwrap(),
        vec!["2026-11-01".to_string(), "2026-10-31".to_string()]
    );

    // items 视图：六列契约定型，title=COALESCE(description,'')，domain='vision'。
    let view: Vec<(String, String, String, Option<String>, String, bool)> =
        sqlx::query_as("SELECT id, title, domain, cover_thumb_id, updated_at, deleted FROM items")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(view.len(), 3);
    assert_eq!(view[0].2, "vision");
    assert_eq!(view[0].3.as_deref(), Some("thumb-p1"));
    assert!(view.iter().any(|r| r.0 == "p2" && r.1.is_empty()));
    assert!(view.iter().any(|r| r.0 == "p1" && r.1 == "外滩夜景"));

    // 软删三列：p2 软删（VIS-35）→ 时间线不见 → 还原 → 再见 → 再删 → 到期清理。
    assert_eq!(
        soft_delete(&pool, "p2", "2026-12-01T00:00:00.000Z")
            .await
            .unwrap(),
        1
    );
    let row = get_photo(&pool, "p2").await.unwrap().unwrap();
    assert!(row.deleted && row.deleted_at.is_some() && row.purge_after.is_some());
    assert_eq!(list_timeline(&pool, 10, 0).await.unwrap().len(), 2);
    assert_eq!(
        purge_expired(&pool, "2026-11-15T00:00:00.000Z")
            .await
            .unwrap(),
        0
    );
    restore(&pool, "p2").await.unwrap();
    assert_eq!(list_timeline(&pool, 10, 0).await.unwrap().len(), 3);
    soft_delete(&pool, "p2", "2026-12-01T00:00:00.000Z")
        .await
        .unwrap();
    assert_eq!(
        purge_expired(&pool, "2026-12-01T00:00:00.000Z")
            .await
            .unwrap(),
        1
    );
    assert!(get_photo(&pool, "p2").await.unwrap().is_none());

    // 六表：categories/albums/tags upsert + 联结表 link。
    upsert_categories(
        &pool,
        &[
            CategoryRow {
                id: "c1".into(),
                name: "风景".into(),
                color: Some("#0f0".into()),
                sort: 10,
            },
            CategoryRow {
                id: "c2".into(),
                name: "旅行".into(),
                color: None,
                sort: 20,
            },
        ],
    )
    .await
    .unwrap();
    link_category(&pool, "p1", "c1").await.unwrap();
    link_category(&pool, "p1", "c1").await.unwrap();
    upsert_albums(
        &pool,
        &[AlbumRow {
            id: "alb-1".into(),
            name: "家庭".into(),
        }],
    )
    .await
    .unwrap();
    upsert_tags(
        &pool,
        &[TagRow {
            id: "t1".into(),
            name: "海边".into(),
        }],
    )
    .await
    .unwrap();
    link_tag(&pool, "p1", "t1").await.unwrap();

    // annotations：insert→list_by_photo（VIS-16 解说/标注投影）。
    insert_annotation(&pool, "a1", "p1", "text", "{\"t\":\"解说一\"}")
        .await
        .unwrap();
    insert_annotation(&pool, "a2", "p1", "rect", "{\"x\":1}")
        .await
        .unwrap();
    assert_eq!(list_annotations(&pool, "p1").await.unwrap().len(), 2);

    // vision_uploads：入队→状态机 queued→uploading→done（VIS-36 队列持久化）。
    enqueue_upload(&pool, "u1", Some("p1"), "D:/photos/a.jpg")
        .await
        .unwrap();
    let queued = list_by_status(&pool, "queued", 10).await.unwrap();
    assert_eq!(queued.len(), 1);
    assert_eq!(queued[0].status, "queued");
    transition_upload(&pool, "u1", "uploading").await.unwrap();
    transition_upload(&pool, "u1", "done").await.unwrap();
    let done: UploadRow = get_upload(&pool, "u1").await.unwrap().unwrap();
    assert_eq!(done.status, "done");

    // sync_outbox 零生产者：表在、schema 纪律满足（§5.1 九库各一份）。
    let outbox_tables: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name IN \
         ('photos','vision_uploads','vision_categories','vision_albums','vision_tags', \
         'photo_categories','photo_tags','annotations','sync_outbox','schema_version')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(outbox_tables, 10);

    // 收尾快检。
    assert_eq!(quick_check(&pool).await.unwrap(), "ok");
}

#[tokio::test]
async fn vision_db_greenfield_negative() {
    let pool = pool().await;

    // 负例 1：非法 upload status 被 DB CHECK 拒绝。
    enqueue_upload(&pool, "u1", None, "D:/photos/a.jpg")
        .await
        .unwrap();
    assert!(transition_upload(&pool, "u1", "pending").await.is_err());

    // 负例 2：photos 全列回读不含该行时返 None（软删/出清后）。
    assert!(get_photo(&pool, "ghost").await.unwrap().is_none());

    // 负例 3：annotations 空相册列表为空。
    assert!(list_annotations(&pool, "ghost").await.unwrap().is_empty());

    // 负例 4：uploads done 列表为空（仅 queued 一条）。
    assert!(list_by_status(&pool, "done", 10).await.unwrap().is_empty());

    // 负例 5：空批 upsert 直接 0，不查库。
    assert_eq!(upsert_photos(&pool, &[]).await.unwrap(), 0);
    assert_eq!(upsert_categories(&pool, &[]).await.unwrap(), 0);
    assert_eq!(upsert_albums(&pool, &[]).await.unwrap(), 0);
    assert_eq!(upsert_tags(&pool, &[]).await.unwrap(), 0);

    // 快检仍 ok（CHECK 拒绝不损伤库）。
    assert_eq!(quick_check(&pool).await.unwrap(), "ok");
}

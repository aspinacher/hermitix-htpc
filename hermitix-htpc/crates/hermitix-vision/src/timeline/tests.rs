#![cfg(test)]
#[allow(unused_imports)]
use super::*;
#[allow(unused_imports)]
use crate::client::{VisionClient, VisionError};
#[allow(unused_imports)]
use crate::db;
#[allow(unused_imports)]
use hermitix_net::Queue;
#[allow(unused_imports)]
use serde::Deserialize;
#[allow(unused_imports)]
use serde::Serialize;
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

fn photo_dto(id: &str) -> PhotoDto {
    PhotoDto {
        id: id.to_string(),
        object_key: Some(format!("vision/{id}.jpg")),
        file_size: Some(2048),
        width: Some(1920),
        height: Some(1080),
        format: Some("jpg".to_string()),
        taken_at: Some("2026-11-01T10:00:00.000Z".to_string()),
        thumb_key: Some(format!("thumb-{id}")),
        gallery_id: Some("g-1".to_string()),
        content_hash: Some(format!("hash-{id}")),
        categories_csv: None,
        tags_csv: None,
        anno_count: 0,
    }
}

fn photo_row(id: &str, taken_at: &str, favorite: bool) -> db::photos::PhotoRow {
    db::photos::PhotoRow {
        id: id.to_string(),
        object_key: Some(format!("vision/{id}.jpg")),
        file_size: Some(2048),
        width: Some(1920),
        height: Some(1080),
        format: Some("jpg".to_string()),
        taken_at: Some(taken_at.to_string()),
        thumb_key: Some(format!("thumb-{id}")),
        categories_csv: None,
        anno_count: 0,
        tags_csv: None,
        camera: None,
        lens: None,
        iso: None,
        aperture: None,
        shutter: None,
        gps: None,
        favorite,
        album_id: None,
        description: None,
        deleted: false,
        deleted_at: None,
        purge_after: None,
    }
}

/// photos GET 回包 camelCase 实体 + 信封回显（date/limit/offset/filter）；
/// 无 total 字段（T-VIS-01/03：结构体不设该列，缺省亦不影响解析）。
#[tokio::test]
async fn photos_page_dto_parses_camel_case_envelope() {
    let raw = r#"{"items":[
        {"id":"p1","objectKey":"vision/a.jpg","fileSize":2048,"width":1920,"height":1080,
         "format":"jpg","takenAt":"2026-11-01T09:30:00.000Z","thumbKey":"thumb-p1",
         "galleryId":"g1","contentHash":"abc","categoriesCsv":"c1;c2","tagsCsv":"t1","annoCount":2},
        {"id":"p2","objectKey":null,"fileSize":null,"width":null,"height":null,
         "format":null,"takenAt":null,"thumbKey":null,"galleryId":null,"contentHash":null,
         "categoriesCsv":null,"tagsCsv":null,"annoCount":0}
    ],"date":"2026-11-01","limit":60,"offset":120,"filter":"date"}"#;
    let page: PhotosPageDto = serde_json::from_str(raw).expect("photos 回包应可解析");
    assert_eq!(page.items.len(), 2);
    let p = &page.items[0];
    assert_eq!(p.id, "p1");
    assert_eq!(p.object_key.as_deref(), Some("vision/a.jpg"));
    assert_eq!(p.file_size, Some(2048));
    assert_eq!(p.taken_at.as_deref(), Some("2026-11-01T09:30:00.000Z"));
    assert_eq!(p.gallery_id.as_deref(), Some("g1"));
    assert_eq!(p.content_hash.as_deref(), Some("abc"));
    assert_eq!(p.categories_csv.as_deref(), Some("c1;c2"));
    assert_eq!(p.tags_csv.as_deref(), Some("t1"));
    assert_eq!(p.anno_count, 2);
    assert_eq!(page.date.as_deref(), Some("2026-11-01"));
    assert_eq!(page.limit, 60);
    assert_eq!(page.offset, 120);
    assert_eq!(page.filter.as_deref(), Some("date"));
    // 服务端 null → None（第二项全 null 可选列）。
    let q = &page.items[1];
    assert!(q.object_key.is_none() && q.taken_at.is_none() && q.gallery_id.is_none());
    assert_eq!(q.anno_count, 0);
}

/// 同载荷 snake_case 字段名（盘点列口径）也应可解析（alias 双收）。
#[tokio::test]
async fn photo_dto_parses_snake_case_aliases() {
    let dto: PhotoDto = serde_json::from_str(
        r#"{"id":"p9","object_key":"vision/x.jpg","file_size":9,"taken_at":"2026-10-31T10:00:00.000Z",
            "thumb_key":"t9","gallery_id":"g9","content_hash":"h9","categories_csv":"c9",
            "tags_csv":"t9","anno_count":1}"#,
    )
    .unwrap();
    assert_eq!(dto.object_key.as_deref(), Some("vision/x.jpg"));
    assert_eq!(dto.file_size, Some(9));
    assert_eq!(dto.taken_at.as_deref(), Some("2026-10-31T10:00:00.000Z"));
    assert_eq!(dto.thumb_key.as_deref(), Some("t9"));
    assert_eq!(dto.gallery_id.as_deref(), Some("g9"));
    assert_eq!(dto.anno_count, 1);
}

/// 缺省信封字段回落契约默认（limit=60/offset=0）；空/裸对象均可解析。
#[tokio::test]
async fn photos_page_dto_defaults_on_missing_fields() {
    let page: PhotosPageDto = serde_json::from_str(r#"{"items":[]}"#).unwrap();
    assert_eq!(page.limit, 60);
    assert_eq!(page.offset, 0);
    assert!(page.date.is_none() && page.filter.is_none());
    let page2: PhotosPageDto = serde_json::from_str("{}").unwrap();
    assert_eq!((page2.limit, page2.offset), (60, 0));
    assert!(page2.items.is_empty());
}

/// limit clamp 1..500（默认 60 原样）+ offset 负值归 0。
#[test]
fn clamp_limit_offset_boundaries() {
    assert_eq!(clamp_limit(60), 60);
    assert_eq!(clamp_limit(0), 1);
    assert_eq!(clamp_limit(-7), 1);
    assert_eq!(clamp_limit(1), 1);
    assert_eq!(clamp_limit(500), 500);
    assert_eq!(clamp_limit(501), 500);
    assert_eq!(clamp_offset(-3), 0);
    assert_eq!(clamp_offset(0), 0);
    assert_eq!(clamp_offset(120), 120);
}

/// 筛选 query 只拼盘点 Filters 列明键；空串忽略；favorite 布尔小写序列化。
#[test]
fn filter_pairs_emit_only_known_keys() {
    let f = TimelineFilter {
        date: Some("2026-11-01"),
        from: Some("2026-10-01"),
        to: Some("2026-11-30"),
        favorite: Some(true),
        gallery_id: Some("g1"),
        category_id: Some("c1"),
        tag_id: Some("t1"),
    };
    assert_eq!(
        f.pairs(),
        vec![
            ("date".to_string(), "2026-11-01".to_string()),
            ("from".to_string(), "2026-10-01".to_string()),
            ("to".to_string(), "2026-11-30".to_string()),
            ("favorite".to_string(), "true".to_string()),
            ("galleryId".to_string(), "g1".to_string()),
            ("categoryId".to_string(), "c1".to_string()),
            ("tagId".to_string(), "t1".to_string()),
        ]
    );
    // 空串值忽略；favorite=false 显式下发；默认全空 → 零参数。
    let partial = TimelineFilter {
        date: Some(""),
        from: None,
        favorite: Some(false),
        ..Default::default()
    };
    assert_eq!(
        partial.pairs(),
        vec![("favorite".to_string(), "false".to_string())]
    );
    assert!(TimelineFilter::default().pairs().is_empty());
}

/// 投影不回滚语义：EXIF 六列/favorite/album_id/description/deleted 保留既有本地值，
/// 服务端列整体覆写（media to_row 家族口径；T-VIS-04）。
#[tokio::test]
async fn project_page_preserves_local_columns() {
    let pool = pool().await;
    // 既有本地行：EXIF 六列 + favorite + album_id + description 全有本地值。
    let mut seeded = photo_row("p1", "2026-11-01T10:00:00.000Z", true);
    seeded.camera = Some("Sony A7IV".into());
    seeded.lens = Some("FE 24-70".into());
    seeded.iso = Some(400);
    seeded.aperture = Some("f/2.8".into());
    seeded.shutter = Some("1/250".into());
    seeded.gps = Some("31.23,121.47".into());
    seeded.album_id = Some("alb-1".into());
    seeded.description = Some("海边落日".into());
    db::photos::upsert_photos(&pool, &[seeded]).await.unwrap();
    // 服务端单页（无 EXIF/favorite 列）投影。
    let page: PhotosPageDto = serde_json::from_str(
        r#"{"items":[{"id":"p1","objectKey":"vision/new.jpg","fileSize":999,"annoCount":3}],
           "limit":60,"offset":0}"#,
    )
    .unwrap();
    assert_eq!(project_page(&pool, &page).await.unwrap(), 1);
    let row = db::photos::get_photo(&pool, "p1").await.unwrap().unwrap();
    assert_eq!(
        row.object_key.as_deref(),
        Some("vision/new.jpg"),
        "服务端列覆写"
    );
    assert_eq!(row.file_size, Some(999));
    assert_eq!(row.anno_count, 3);
    assert!(row.favorite, "favorite 本地置顶列不被整批投影清掉");
    assert_eq!(
        row.camera.as_deref(),
        Some("Sony A7IV"),
        "EXIF 本地解析值保留"
    );
    assert_eq!(row.iso, Some(400));
    assert_eq!(row.album_id.as_deref(), Some("alb-1"));
    assert_eq!(row.description.as_deref(), Some("海边落日"));
    // 新行（本地无既有）：EXIF/favorite 落空值（等服务端投影 + 本地解析回填）。
    let page2: PhotosPageDto =
        serde_json::from_str(r#"{"items":[{"id":"p2","objectKey":"v/2.jpg"}]}"#).unwrap();
    project_page(&pool, &page2).await.unwrap();
    let fresh = db::photos::get_photo(&pool, "p2").await.unwrap().unwrap();
    assert!(!fresh.favorite && fresh.camera.is_none());
    assert!(!fresh.deleted);
}

/// 本地分页口径：排 deleted + favorite 置顶 + taken_at 倒序 + limit/offset。
#[tokio::test]
async fn local_page_orders_favorite_first_excludes_deleted() {
    let pool = pool().await;
    let rows = vec![
        photo_row("p1", "2026-11-01T10:00:00.000Z", false),
        photo_row("p2", "2026-11-02T10:00:00.000Z", false),
        photo_row("p3", "2026-11-03T10:00:00.000Z", false),
        photo_row("p4", "2026-11-04T10:00:00.000Z", false),
    ];
    db::photos::upsert_photos(&pool, &rows).await.unwrap();
    db::photos::soft_delete(&pool, "p4", "2026-12-04T00:00:00.000Z")
        .await
        .unwrap();
    set_favorite_local(&pool, "p1", true).await.unwrap();
    let ids: Vec<String> = local_page(&pool, 10, 0)
        .await
        .unwrap()
        .into_iter()
        .map(|b| b.id)
        .collect();
    assert_eq!(ids, vec!["p1", "p3", "p2"]);
    let page = local_page(&pool, 1, 1).await.unwrap();
    assert_eq!(page.len(), 1);
    assert_eq!(page[0].id, "p3");
    // 不存在 id：影响 0 行。
    assert_eq!(set_favorite_local(&pool, "nope", true).await.unwrap(), 0);
}

/// 读侧优先：本地缓存命中直接返回（不发请求）；offset 越界=末页之后不回源。
/// （connect 只装配客户端不发请求；本地非空路径不触网。）
#[tokio::test]
async fn timeline_page_local_first_hits_cache() {
    let pool = pool().await;
    db::photos::upsert_photos(&pool, &[photo_row("p1", "2026-11-01T10:00:00.000Z", false)])
        .await
        .unwrap();
    let client = VisionClient::connect("192.168.1.10")
        .await
        .expect("connect");
    let filter = TimelineFilter::default();
    let page = timeline_page(&client, &pool, &filter, 60, 0).await.unwrap();
    assert_eq!(page.len(), 1);
    assert_eq!(page[0].id, "p1");
    let beyond = timeline_page(&client, &pool, &filter, 60, 999)
        .await
        .unwrap();
    assert!(beyond.is_empty(), "缓存热+该页空=末页之后，不回源");
}

/// 年月分组（YYYY-MM 标题）+ undated 兜底 + 日粒度吸附锚 local_taken_dates。
#[tokio::test]
async fn group_by_month_sections_and_dates_anchor() {
    let pool = pool().await;
    let rows = vec![
        photo_row("p1", "2026-11-03T10:00:00.000Z", false),
        photo_row("p2", "2026-11-01T18:00:00.000Z", false),
        photo_row("p3", "2026-10-31T09:00:00.000Z", false),
        photo_row("p4", "2025-12-31T23:00:00.000Z", false),
    ];
    db::photos::upsert_photos(&pool, &rows).await.unwrap();
    let local = local_page(&pool, 60, 0).await.unwrap();
    let sections = group_by_month(&local);
    let titled: Vec<&str> = sections.iter().map(|s| s.month.as_str()).collect();
    assert_eq!(titled, vec!["2026-11", "2026-10", "2025-12"]);
    assert_eq!(sections[0].photo_ids, vec!["p1", "p2"], "组内沿用倒序");
    // 无 taken_at 的照片归 undated（SQLite DESC 下 NULL 落末位）。
    let mut undated = photo_row("p9", "2026-11-01T10:00:00.000Z", false);
    undated.taken_at = None;
    db::photos::upsert_photos(&pool, &[undated]).await.unwrap();
    let again = group_by_month(&local_page(&pool, 60, 0).await.unwrap());
    assert!(again
        .iter()
        .any(|s| s.month == "undated" && s.photo_ids == vec!["p9".to_string()]));
    // 吸附锚：日粒度 DISTINCT 降序（list_taken_dates）。
    assert_eq!(
        local_taken_dates(&pool).await.unwrap(),
        vec![
            "2026-11-03".to_string(),
            "2026-11-01".to_string(),
            "2026-10-31".to_string(),
            "2025-12-31".to_string(),
        ]
    );
    // month_key 单元口径。
    assert_eq!(month_key(Some("2026-11-01T10:00:00.000Z")), "2026-11");
    assert_eq!(month_key(None), "undated");
    assert_eq!(month_key(Some("")), "undated");
    assert_eq!(month_key(Some("2026")), "undated", "长度不足 7 视同无日期");
    // D23：前 7 字节跨多字节字符边界不 panic，落 undated 兜底。
    assert_eq!(month_key(Some("日本語タイムラインx")), "undated");
    assert_eq!(
        month_key(Some("2026年11月1日撮影")),
        "2026年",
        "边界内正常取前 7 字节（=2026年 7 字节恰为字符边界）"
    );
}

/// VIS-23 批量选择集：toggle 去重保序 + 本地预检（幽灵 id 剔除；冷缓存放行）。
#[tokio::test]
async fn selection_set_and_local_precheck() {
    let pool = pool().await;
    let mut sel = PhotoSelection::new();
    assert!(sel.is_empty());
    sel.add("p1");
    sel.add("p2");
    sel.add("p1"); // 幂等去重
    assert_eq!(sel.len(), 2);
    assert_eq!(
        sel.ids(),
        &["p1".to_string(), "p2".to_string()],
        "按加入序保序"
    );
    assert!(sel.contains("p2"));
    sel.toggle("p2");
    assert!(!sel.contains("p2"));
    sel.toggle("p3");
    assert!(sel.contains("p3"));
    sel.remove("p9"); // 不存在即无操作
    assert_eq!(sel.len(), 2);
    sel.clear();
    assert!(sel.is_empty());

    // 冷缓存（本地空）：无法核验 → 原样放行（服务端 404 收敛）。
    let mut cold = PhotoSelection::new();
    cold.add("ghost");
    assert_eq!(
        verify_existing(&pool, &cold).await.unwrap().ids(),
        cold.ids()
    );

    // 热缓存：本地不存在/已软删的 id 被剔除。
    let mut del = photo_row("p2", "2026-11-02T10:00:00.000Z", false);
    del.deleted = true;
    db::photos::upsert_photos(
        &pool,
        &[photo_row("p1", "2026-11-01T10:00:00.000Z", false), del],
    )
    .await
    .unwrap();
    let mut warm = PhotoSelection::new();
    warm.add("p1");
    warm.add("p2");
    warm.add("ghost");
    let kept = verify_existing(&pool, &warm).await.unwrap();
    assert_eq!(kept.ids(), &["p1".to_string()]);
}

/// DTO → 行 的列映射单元（服务端列覆写基底由 blank 行提供）。
#[tokio::test]
async fn photo_dto_to_row_maps_server_columns() {
    let dto = photo_dto("p1");
    // DTO 层 galleryId 有值（photos 表无对应列，不投影）。
    assert_eq!(dto.gallery_id.as_deref(), Some("g-1"));
    let row = dto.to_row(None);
    assert_eq!(row.id, "p1");
    assert_eq!(row.object_key.as_deref(), Some("vision/p1.jpg"));
    assert_eq!(row.taken_at.as_deref(), Some("2026-11-01T10:00:00.000Z"));
    assert_eq!(row.anno_count, 0);
    // 空白基底：本地列全空/false。
    assert!(!row.favorite);
    assert!(!row.deleted);
    assert!(row.camera.is_none() && row.album_id.is_none() && row.description.is_none());
    // 既有行：favorite 本地置顶列保留（不回滚语义）。
    let existing = photo_row("p1", "2026-11-01T10:00:00.000Z", true);
    let merged = dto.to_row(Some(&existing));
    assert!(merged.favorite, "既有本地置顶列保留");
    assert_eq!(merged.anno_count, 0);
}

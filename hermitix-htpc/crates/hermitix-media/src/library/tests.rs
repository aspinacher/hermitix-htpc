#![cfg(test)]
#[allow(unused_imports)]
use super::*;
#[allow(unused_imports)]
use crate::client::{MediaClient, MediaError};
#[allow(unused_imports)]
use crate::db;
#[allow(unused_imports)]
use hermitix_net::Queue;
#[allow(unused_imports)]
use serde::{Deserialize, Serialize};
#[allow(unused_imports)]
use sqlx::SqlitePool;
#[allow(unused_imports)]
use std::collections::{HashMap, HashSet};

#[allow(unused_imports)]
use super::*;
#[allow(unused_imports)]
use crate::db::run_migrations;

async fn pool() -> SqlitePool {
    let pool = crate::db::connect("sqlite::memory:").await.unwrap();
    run_migrations(&pool).await.unwrap();
    pool
}

fn item_dto(id: &str, title_raw: &str, category_id: Option<&str>) -> MediaItemDto {
    MediaItemDto {
        id: id.to_string(),
        title: None,
        title_raw: Some(title_raw.to_string()),
        object_key: Some(format!("media/{id}.mkv")),
        category_id: category_id.map(Into::into),
        library_id: Some("lib-1".to_string()),
        file_size: Some(1024),
        duration: Some(600),
        width: Some(1920),
        height: Some(1080),
        format: Some("mkv".to_string()),
        cover_thumb_id: Some(format!("thumb-{id}")),
        rating: Some(1),
    }
}

fn cat_dto(
    id: &str,
    parent_id: Option<&str>,
    name: &str,
    sort: i64,
    item_count: Option<i64>,
) -> CategoryDto {
    CategoryDto {
        id: id.to_string(),
        name: name.to_string(),
        parent_id: parent_id.map(Into::into),
        icon: None,
        sort: Some(sort),
        item_count,
    }
}

fn cat_row(
    id: &str,
    parent_id: Option<&str>,
    name: &str,
    sort: i64,
) -> db::categories::CategoryRow {
    db::categories::CategoryRow {
        id: id.to_string(),
        parent_id: parent_id.map(Into::into),
        name: name.to_string(),
        icon: None,
        sort,
        deleted: false,
    }
}

/// 单页 JSON 反序列化：L2 实测形态（camelCase 实体 + snake_case 信封）。
#[tokio::test]
async fn media_list_dto_parses_camel_case_items() {
    let raw = r#"{"page":1,"size":50,"total":2,"items":[
        {"id":"m1","titleRaw":"SE7 测试","objectKey":"media/a.mp4","fileSize":29,
         "duration":600,"width":1920,"height":1080,"categoryId":"c1","libraryId":"l1"},
        {"id":"m2","titleRaw":"B","objectKey":"media/b.mp4","fileSize":10,
         "duration":null,"width":null,"height":null,"categoryId":null,"libraryId":null}
    ]}"#;
    let dto: MediaListDto = serde_json::from_str(raw).expect("单页 JSON 应可解析");
    assert_eq!(dto.page, 1);
    assert_eq!(dto.size, 50);
    assert_eq!(dto.total, 2);
    assert_eq!(dto.items.len(), 2);
    assert_eq!(dto.items[0].title_raw.as_deref(), Some("SE7 测试"));
    assert_eq!(dto.items[0].object_key.as_deref(), Some("media/a.mp4"));
    assert_eq!(dto.items[0].file_size, Some(29));
    assert_eq!(dto.items[0].display_title(), "SE7 测试");
    assert_eq!(dto.items[0].category_id.as_deref(), Some("c1"));
    assert_eq!(dto.items[1].duration, None, "服务端 null 应映射 None");
    assert_eq!(dto.items[1].category_id, None);
}

/// 同载荷 snake_case 字段名（盘点列口径）也应可解析（alias 双收）。
#[tokio::test]
async fn media_list_dto_parses_snake_case_items() {
    let raw = r#"{"page":2,"size":50,"total":1,"items":[
        {"id":"m9","title":"刮削题","title_raw":"原始题","object_key":"media/c.mp4",
         "file_size":7,"duration":1,"width":2,"height":3,"category_id":"c9",
         "library_id":"l9","format":"mp4","cover_thumb_id":"t9","rating":2}
    ]}"#;
    let dto: MediaListDto = serde_json::from_str(raw).expect("snake_case 载荷应可解析");
    let it = &dto.items[0];
    assert_eq!(it.title_raw.as_deref(), Some("原始题"));
    assert_eq!(it.title.as_deref(), Some("刮削题"));
    assert_eq!(it.display_title(), "刮削题", "title 优先于 titleRaw");
    assert_eq!(it.object_key.as_deref(), Some("media/c.mp4"));
    assert_eq!(it.file_size, Some(7));
    assert_eq!(it.rating, Some(2));
}

/// 空 items + 缺省 page/size 回落默认（MEDIA-19 非数字静默回落同口径）。
#[tokio::test]
async fn media_list_dto_defaults_on_missing_fields() {
    let dto: MediaListDto = serde_json::from_str(r#"{"total":0,"items":[]}"#).unwrap();
    assert_eq!((dto.page, dto.size), (1, 50));
    let dto2: MediaListDto = serde_json::from_str("{}").unwrap();
    assert_eq!((dto2.page, dto2.size), (1, 50));
    assert_eq!(dto2.total, 0);
    assert!(dto2.items.is_empty());
}

/// 库 DTO 双形态（storagePath/storagePath 驼峰与 snake 均可解析）。
#[tokio::test]
async fn library_dto_parses_both_cases() {
    let camel: LibraryDto =
        serde_json::from_str(r#"{"id":"l1","name":"电影库","type":"local","storagePath":"/data","scanCron":"0 3 * * *"}"#)
            .unwrap();
    assert_eq!(camel.name, "电影库");
    assert_eq!(camel.lib_type.as_deref(), Some("local"));
    assert_eq!(camel.storage_path.as_deref(), Some("/data"));
    let snake: LibraryDto = serde_json::from_str(
        r#"{"id":"l2","name":"剧集库","type":"smb","storage_path":"//nas","scan_cron":null}"#,
    )
    .unwrap();
    assert_eq!(snake.storage_path.as_deref(), Some("//nas"));
    assert_eq!(snake.scan_cron, None);
}

/// db 投影往返：cache_items → get_item/list_first_frame 回读一致；二次投影保留本地进度。
#[tokio::test]
async fn cache_items_projection_roundtrip() {
    let pool = pool().await;
    let dtos = vec![
        item_dto("m1", "Alpha", Some("c1")),
        item_dto("m2", "Beta", None),
    ];
    assert_eq!(cache_items(&pool, &dtos).await.unwrap(), 2);
    let row = db::items::get_item(&pool, "m1").await.unwrap().unwrap();
    assert_eq!(row.title, "Alpha");
    assert_eq!(row.object_key.as_deref(), Some("media/m1.mkv"));
    assert_eq!(row.category_id.as_deref(), Some("c1"));
    assert_eq!(row.file_size, Some(1024));
    assert!(!row.watched);
    let briefs = db::items::list_first_frame(&pool, None, 10).await.unwrap();
    assert_eq!(briefs.len(), 2);
    // 本地反写进度后二次投影：watched/last_position 不被整批 upsert 清掉（不回滚语义）。
    db::items::write_local_progress(&pool, "m1", true, 4210)
        .await
        .unwrap();
    assert_eq!(cache_items(&pool, &dtos).await.unwrap(), 2);
    let again = db::items::get_item(&pool, "m1").await.unwrap().unwrap();
    assert!(again.watched);
    assert_eq!(again.last_position, 4210);
}

/// flatten：父在前子缩进、同级 (sort,name) 保序、item_count 透传。
#[tokio::test]
async fn flatten_orders_parents_before_children() {
    let cats = vec![
        cat_dto("anime", None, "动漫", 3, Some(9)),
        cat_dto("movie", None, "电影", 1, Some(12)),
        cat_dto("movie-cn", Some("movie"), "华语", 2, None),
        cat_dto("movie-us", Some("movie"), "欧美", 1, None),
    ];
    let nodes = flatten_categories(&cats);
    let ids: Vec<&str> = nodes.iter().map(|n| n.id.as_str()).collect();
    assert_eq!(ids, vec!["movie", "movie-us", "movie-cn", "anime"]);
    assert_eq!(nodes[0].depth, 0);
    assert_eq!(nodes[0].item_count, Some(12));
    assert_eq!(nodes[1].depth, 1);
    assert_eq!(nodes[1].id, "movie-us");
    assert_eq!(nodes[3].depth, 0);
}

/// flatten 环保护：parent 环附根（root→a，再 a→c→b→a 成环）不丢节点不死循环。
#[tokio::test]
async fn flatten_breaks_parent_cycle_without_losing_nodes() {
    let cats = vec![
        cat_dto("root", None, "根", 1, None),
        cat_dto("a", Some("root"), "A", 1, None),
        cat_dto("b", Some("c"), "B", 1, None),
        cat_dto("c", Some("a"), "C", 1, None),
    ];
    let nodes = flatten_categories(&cats);
    let ids: Vec<&str> = nodes.iter().map(|n| n.id.as_str()).collect();
    assert_eq!(ids.len(), 4, "环上节点不丢");
    assert!(
        ids.contains(&"root") && ids.contains(&"a") && ids.contains(&"b") && ids.contains(&"c")
    );
    // 环剪断后 depth 仍单调可达：root(0) → a(1) → c(2) → b(3)。
    let depth = |id: &str| nodes.iter().find(|n| n.id == id).unwrap().depth;
    assert_eq!(depth("root"), 0);
    assert_eq!(depth("a"), 1);
    assert_eq!(depth("c"), 2);
    assert_eq!(depth("b"), 3);
}

/// flatten 自环：a.parent=a 剪断，节点仍由补扫输出一次（不死循环不丢节点）。
#[tokio::test]
async fn flatten_breaks_self_loop() {
    let cats = vec![
        cat_dto("a", Some("a"), "自环", 1, None),
        cat_dto("root", None, "根", 1, None),
    ];
    let nodes = flatten_categories(&cats);
    let ids: Vec<&str> = nodes.iter().map(|n| n.id.as_str()).collect();
    assert_eq!(ids, vec!["root", "a"], "自环节点补扫一次");
    assert_eq!(nodes[1].depth, 0);
}

/// flatten 空输入 + 深度上限剪断（超 MAX_CATEGORY_DEPTH 的深链不爆栈）。
#[tokio::test]
async fn flatten_empty_and_depth_cap() {
    let empty: Vec<CategoryDto> = Vec::new();
    assert!(flatten_categories(&empty).is_empty());
    // 构造 20 层深链：根(0)→d1(1)→…→d19；depth 上限 16 剪断，残节点补扫不丢。
    let mut cats = vec![cat_dto("root", None, "根", 0, None)];
    for i in 1..20 {
        let parent = if i == 1 {
            "root".to_string()
        } else {
            format!("d{}", i - 1)
        };
        cats.push(cat_dto(
            &format!("d{i}"),
            Some(parent.as_str()),
            &format!("D{i}"),
            0,
            None,
        ));
    }
    let nodes = flatten_categories(&cats);
    assert_eq!(nodes.len(), 20, "深链节点不丢（补扫兜底）");
}

/// 缓存行同口径扁平化（本地树读侧往返）。
#[tokio::test]
async fn local_category_tree_roundtrip_with_cycle_safety() {
    let pool = pool().await;
    let rows = vec![
        cat_row("root", None, "根", 1),
        cat_row("a", Some("b"), "A", 1),
        cat_row("b", Some("a"), "B", 1),
    ];
    db::categories::refresh_categories(&pool, &rows)
        .await
        .unwrap();
    let nodes = local_category_tree(&pool).await.unwrap();
    assert_eq!(nodes.len(), 3, "缓存行成环同样不丢节点");
    assert_eq!(nodes[0].id, "root");
    // 缓存行无线计数：item_count 恒 None。
    assert!(nodes.iter().all(|n| n.item_count.is_none()));
}

/// MEDIA-31/32 请求体两形态：None 字段不出现在 body；name/parent_id 字段名原样。
#[tokio::test]
async fn category_write_bodies_serde_two_forms() {
    let with_parent = CategoryCreateBody {
        name: "动漫".into(),
        parent_id: Some("root".into()),
    };
    assert_eq!(
        serde_json::to_value(&with_parent).unwrap(),
        serde_json::json!({"name": "动漫", "parent_id": "root"})
    );
    let no_parent = CategoryCreateBody {
        name: "电影".into(),
        parent_id: None,
    };
    assert_eq!(
        serde_json::to_value(&no_parent).unwrap(),
        serde_json::json!({"name": "电影"}),
        "parent_id None 时不出现（ScanBody skip 口径）"
    );
    assert_eq!(
        serde_json::to_value(&CategoryUpdateBody {
            name: Some("新名".into())
        })
        .unwrap(),
        serde_json::json!({"name": "新名"})
    );
    assert_eq!(
        serde_json::to_value(CategoryUpdateBody::default()).unwrap(),
        serde_json::json!({}),
        "update 全 None=空 body（调用方 validate 先行拦截，不会真发空更新）"
    );
    // 反序列化回读（roundtrip：字段名 name/parent_id 与服务端契约 body 一致）。
    let back: CategoryCreateBody =
        serde_json::from_str(r#"{"name":"剧集","parent_id":"root"}"#).unwrap();
    assert_eq!(back.name, "剧集");
    assert_eq!(back.parent_id.as_deref(), Some("root"));
    let back2: CategoryCreateBody = serde_json::from_str(r#"{"name":"电影"}"#).unwrap();
    assert!(back2.parent_id.is_none(), "父可省");
}

/// 空 name 客户端先行拦截两条（MEDIA-31 create=防呆：服务端无 name 校验、
/// NOT NULL 硬插→500；MEDIA-32 update=服务端实证 400）。
#[tokio::test]
async fn category_bodies_reject_empty_name() {
    // create：空串/纯空白拦截，非空放行。
    assert!(matches!(
        CategoryCreateBody {
            name: String::new(),
            parent_id: None
        }
        .validate(),
        Err(MediaError::Validation(_))
    ));
    assert!(matches!(
        CategoryCreateBody {
            name: "  ".into(),
            parent_id: None
        }
        .validate(),
        Err(MediaError::Validation(_))
    ));
    assert!(CategoryCreateBody {
        name: "动漫".into(),
        parent_id: None
    }
    .validate()
    .is_ok());
    // update：None=空更新 / 空串均拦截；非空放行。
    assert!(matches!(
        CategoryUpdateBody::default().validate(),
        Err(MediaError::Validation(_))
    ));
    assert!(matches!(
        CategoryUpdateBody {
            name: Some(String::new())
        }
        .validate(),
        Err(MediaError::Validation(_))
    ));
    assert!(CategoryUpdateBody {
        name: Some("综艺".into())
    }
    .validate()
    .is_ok());
}

/// create/update 本地段往返：回包实体 → 同调用 upsert 落缓存 → local_category_tree 可见。
#[tokio::test]
async fn create_response_refreshes_local_tree() {
    let pool = pool().await;
    let parent = cat_dto("root", None, "根", 1, Some(3));
    refresh_category_cache(&pool, &parent).await.unwrap();
    // create 回包实体（服务端 201 平铺 Category，DTO 直接解析）→ 本地同调用刷新。
    let created = cat_dto("c-new", Some("root"), "新分类", 2, None);
    refresh_category_cache(&pool, &created).await.unwrap();
    let nodes = local_category_tree(&pool).await.unwrap();
    let node = nodes
        .iter()
        .find(|n| n.id == "c-new")
        .expect("新分类应可见");
    assert_eq!(node.name, "新分类");
    assert_eq!(node.depth, 1, "挂在 root 下");
    // update 回包实体二次 upsert：幂等不增生（同路径）。
    refresh_category_cache(&pool, &created).await.unwrap();
    assert_eq!(
        local_category_tree(&pool).await.unwrap().len(),
        nodes.len(),
        "二次 upsert 幂等"
    );
}

/// delete 本地段：缓存行消失；二次删/删不存在均幂等不报错（MEDIA-33 本地硬删收敛）。
#[tokio::test]
async fn delete_local_removes_row_idempotent() {
    let pool = pool().await;
    let rows = vec![
        cat_row("c1", None, "电影", 1),
        cat_row("c2", Some("c1"), "华语", 2),
    ];
    db::categories::refresh_categories(&pool, &rows)
        .await
        .unwrap();
    remove_category_local(&pool, "c1").await.unwrap();
    let ids: Vec<String> = local_category_tree(&pool)
        .await
        .unwrap()
        .into_iter()
        .map(|n| n.id)
        .collect();
    assert!(!ids.contains(&"c1".to_string()), "缓存行已删");
    assert!(
        ids.contains(&"c2".to_string()),
        "子行/本地 item 不动（服务端已清，整批投影收敛）"
    );
    // 二次删已删 id 与不存在 id：幂等 0 行，均不报错。
    remove_category_local(&pool, "c1").await.unwrap();
    remove_category_local(&pool, "not-exist").await.unwrap();
}

#![cfg(test)]
#[allow(unused_imports)]
use super::api::*;
#[allow(unused_imports)]
use super::dto::*;
#[allow(unused_imports)]
use super::mapping::*;
#[allow(unused_imports)]
use crate::client::{VisionClient, VisionError};
#[allow(unused_imports)]
use crate::db;
#[allow(unused_imports)]
use sqlx::SqlitePool;

#[allow(unused_imports)]
use crate::db::run_migrations;

async fn pool() -> SqlitePool {
    let pool = crate::db::connect("sqlite::memory:").await.unwrap();
    run_migrations(&pool).await.unwrap();
    pool
}

fn cat_dto(
    id: &str,
    name: &str,
    color: Option<&str>,
    sort: i64,
    count: Option<i64>,
) -> CategoryDto {
    CategoryDto {
        id: id.to_string(),
        user_id: Some("u-1".to_string()),
        name: name.to_string(),
        color: color.map(Into::into),
        sort: Some(sort),
        created_at: Some("2026-11-01T10:00:00.000Z".to_string()),
        photo_count: count,
    }
}

fn tag_dto(id: &str, name: &str, count: Option<i64>) -> TagDto {
    TagDto {
        id: id.to_string(),
        gallery_id: Some("g-1".to_string()),
        name: name.to_string(),
        created_at: Some("2026-11-01T10:00:00.000Z".to_string()),
        photo_count: count,
    }
}

fn photo_row(id: &str, object_key: &str) -> db::photos::PhotoRow {
    db::photos::PhotoRow {
        id: id.to_string(),
        object_key: Some(object_key.to_string()),
        file_size: Some(2048),
        width: Some(1920),
        height: Some(1080),
        format: Some("jpg".into()),
        taken_at: Some("2026-11-01T10:00:00.000Z".into()),
        thumb_key: Some(format!("thumb-{id}")),
        categories_csv: Some("风景".into()),
        anno_count: 0,
        tags_csv: None,
        camera: None,
        lens: None,
        iso: None,
        aperture: None,
        shutter: None,
        gps: None,
        favorite: false,
        album_id: None,
        description: None,
        deleted: false,
        deleted_at: None,
        purge_after: None,
    }
}

/// CategoryDto 双形态解析（逻辑/物理两族清单复用；photo_count 可空）。
#[tokio::test]
async fn category_dto_parses_both_cases() {
    let camel: CategoryDto = serde_json::from_str(
        r##"{"id":"c1","userId":"u1","name":"风景","color":"#3b82f6","sort":10,
         "createdAt":"2026-11-01T10:00:00.000Z","photoCount":7}"##,
    )
    .unwrap();
    assert_eq!(camel.color.as_deref(), Some("#3b82f6"));
    assert_eq!(camel.sort, Some(10));
    assert_eq!(camel.photo_count, Some(7));
    let snake: CategoryDto = serde_json::from_str(
        r#"{"id":"c2","user_id":"u1","name":"旅行","color":null,"sort":null,
         "created_at":null,"photo_count":null}"#,
    )
    .unwrap();
    assert_eq!(snake.color, None);
    assert_eq!(snake.photo_count, None, "photo_count 可空");
}

/// 批量打标回包：unknown 计入不中断（客户端如实呈现）+ 计数双轨迹。
#[test]
fn category_mark_result_dto_parses_unknown_not_interrupt() {
    let dto: CategoryMarkResultDto = serde_json::from_str(
        r#"{"categoryId":"c1","added":2,"alreadyMarked":1,"unknown":["pX","pY"]}"#,
    )
    .unwrap();
    assert_eq!(dto.category_id, "c1");
    assert_eq!((dto.added, dto.already_marked), (2, 1));
    assert_eq!(dto.unknown, vec!["pX".to_string(), "pY".to_string()]);
    let snake: CategoryMarkResultDto =
        serde_json::from_str(r#"{"category_id":"c1","added":0,"already_marked":3}"#).unwrap();
    assert_eq!(snake.already_marked, 3);
    assert!(snake.unknown.is_empty(), "unknown 缺失按空数组");
}

/// 删回包双形态（`{deleted:cid}` 与 `{deleted:bool,id}`）+ 空 id 收敛为未成立。
#[test]
fn deleted_ref_dto_parses_both_cases() {
    let id_form: DeletedRefDto = serde_json::from_str(r#"{"deleted":"c9"}"#).unwrap();
    assert!(id_form.deleted_ok());
    assert_eq!(id_form.deleted_id(), Some("c9"));
    let bool_form: DeletedRefDto = serde_json::from_str(r#"{"deleted":true,"id":"t9"}"#).unwrap();
    assert!(bool_form.deleted_ok());
    assert_eq!(bool_form.deleted_id(), Some("t9"));
    let empty: DeletedRefDto = serde_json::from_str(r#"{"deleted":""}"#).unwrap();
    assert!(!empty.deleted_ok(), "空 id 不当成功");
}

/// 分类写体 serde 两形态 + 本地预检（create 空名/超长；update 全 None=空更新）。
#[test]
fn category_write_bodies_serde_and_validation() {
    // create：color None 不出现 body；有则 camelCase。
    assert_eq!(
        serde_json::to_value(CategoryCreateBody {
            name: "风景".into(),
            color: None
        })
        .unwrap(),
        serde_json::json!({"name": "风景"})
    );
    assert_eq!(
        serde_json::to_value(CategoryCreateBody {
            name: "风景".into(),
            color: Some("#f00".into())
        })
        .unwrap(),
        serde_json::json!({"name": "风景", "color": "#f00"})
    );
    // update：部分更新 None 跳过；全 None=空 body（validate 拦下）。
    assert_eq!(
        serde_json::to_value(CategoryUpdateBody {
            name: Some("旅行".into()),
            color: None
        })
        .unwrap(),
        serde_json::json!({"name": "旅行"})
    );
    assert_eq!(
        serde_json::to_value(CategoryUpdateBody {
            name: None,
            color: Some("#0f0".into())
        })
        .unwrap(),
        serde_json::json!({"color": "#0f0"})
    );
    assert_eq!(
        serde_json::to_value(CategoryUpdateBody::default()).unwrap(),
        serde_json::json!({})
    );
    // 预检：create 空/超长拦；update 空 name 拦、全 None 拦、单 color 放行。
    assert!(matches!(
        CategoryCreateBody {
            name: "  ".into(),
            color: None
        }
        .validate(),
        Err(VisionError::Validation(_))
    ));
    assert!(matches!(
        CategoryCreateBody {
            name: "x".repeat(256),
            color: None
        }
        .validate(),
        Err(VisionError::Validation(_))
    ));
    assert!(CategoryCreateBody {
        name: "风景".into(),
        color: None
    }
    .validate()
    .is_ok());
    assert!(matches!(
        CategoryUpdateBody {
            name: Some(String::new()),
            color: None
        }
        .validate(),
        Err(VisionError::Validation(_))
    ));
    assert!(
        matches!(
            CategoryUpdateBody::default().validate(),
            Err(VisionError::Validation(_))
        ),
        "全 None=空更新先行拦截"
    );
    assert!(CategoryUpdateBody {
        name: None,
        color: Some("#0f0".into())
    }
    .validate()
    .is_ok());
    // 反序列化 roundtrip：字段名 name/color 与服务端契约 body 一致。
    let back: CategoryUpdateBody =
        serde_json::from_str(r##"{"name":"旅行","color":"#f00"}"##).unwrap();
    assert_eq!(back.name.as_deref(), Some("旅行"));
}

/// 物理分类/图库名本地预检：空、路径分隔符（/ 与 \）、.. 三条（物理目录语义）。
#[test]
fn gallery_category_and_rename_bodies_validation() {
    let ok = |name: &str| GalleryCategoryNameBody { name: name.into() }.validate();
    assert!(matches!(ok(""), Err(VisionError::Validation(_))));
    assert!(matches!(ok("a/b"), Err(VisionError::Validation(_))));
    assert!(matches!(ok("..\\x"), Err(VisionError::Validation(_))));
    assert!(ok("2026-旅行").is_ok());
    // 物理 rename 复用同口径（client 只发请求，禁本地推演迁移结果）。
    assert!(CategoryRenameBody {
        name: "a..b".into()
    }
    .validate()
    .is_err());
    assert!(CategoryRenameBody {
        name: "2026-旅行".into()
    }
    .validate()
    .is_ok());
    assert_eq!(
        serde_json::to_value(CategoryRenameBody { name: "n".into() }).unwrap(),
        serde_json::json!({"name": "n"})
    );
}

/// 标签名本地预检：空、>64、csv 分隔符（;; 与单竖线）三条。
#[test]
fn tag_create_body_validation() {
    let ok = |name: &str| TagCreateBody { name: name.into() }.validate();
    assert!(matches!(ok(""), Err(VisionError::Validation(_))));
    assert!(matches!(
        ok(&"x".repeat(65)),
        Err(VisionError::Validation(_))
    ));
    assert!(ok(&"x".repeat(64)).is_ok(), "64 字符边界放行");
    assert!(matches!(ok("a;;b"), Err(VisionError::Validation(_))));
    assert!(matches!(ok("a|b"), Err(VisionError::Validation(_))));
    assert!(ok("海边").is_ok());
    assert_eq!(
        serde_json::to_value(TagCreateBody {
            name: "海边".into()
        })
        .unwrap(),
        serde_json::json!({"name": "海边"})
    );
}

/// photo tags 写体：空 names/空白条目本地拦截（服务端 400）；序列化 camelCase。
#[test]
fn photo_tag_names_body_rejects_empty_and_blank() {
    assert!(
        matches!(
            PhotoTagNamesBody { names: vec![] }.validate(),
            Err(VisionError::Validation(_))
        ),
        "空 names 先行拦截"
    );
    assert!(
        matches!(
            PhotoTagNamesBody {
                names: vec!["海边".into(), "  ".into()]
            }
            .validate(),
            Err(VisionError::Validation(_))
        ),
        "空白条目逐个拦"
    );
    assert!(PhotoTagNamesBody {
        names: vec!["海边".into(), "家庭".into()]
    }
    .validate()
    .is_ok());
    assert_eq!(
        serde_json::to_value(PhotoTagNamesBody {
            names: vec!["海边".into()]
        })
        .unwrap(),
        serde_json::json!({"names": ["海边"]})
    );
    // move 体：None 字段 skip；空 id/空白 name 拦；皆 None=移回根放行。
    assert_eq!(
        serde_json::to_value(MoveBody::default()).unwrap(),
        serde_json::json!({}),
        "皆空 body=移回图库根"
    );
    assert_eq!(
        serde_json::to_value(MoveBody {
            category_id: Some("c1".into()),
            category_name: None
        })
        .unwrap(),
        serde_json::json!({"categoryId": "c1"})
    );
    assert!(MoveBody {
        category_id: Some(String::new()),
        category_name: None
    }
    .validate()
    .is_err());
    assert!(MoveBody {
        category_id: None,
        category_name: Some("  ".into())
    }
    .validate()
    .is_err());
    assert!(MoveBody::default().validate().is_ok());
}

/// move 回包 Photo 实体解析（非 {ok}；04 §4.2 记载作废）+ 本地投影收敛。
#[tokio::test]
async fn move_body_serde_and_photo_dto_roundtrip() {
    let dto: PhotoDto = serde_json::from_str(
        r#"{"id":"p1","userId":"u1","objectKey":"g1/2026/p1.jpg","fileSize":2048,
         "width":1920,"height":1080,"format":"jpg","takenAt":"2026-11-01T10:00:00.000Z",
         "createdAt":"2026-11-01T10:00:01.000Z","thumbKey":"g1/thumb/p1.jpg",
         "galleryId":"g1","contentHash":"abc","categoriesCsv":"风景","tagsCsv":"海边",
         "annoCount":1}"#,
    )
    .unwrap();
    assert_eq!(dto.object_key.as_deref(), Some("g1/2026/p1.jpg"));
    assert_eq!(dto.categories_csv.as_deref(), Some("风景"));
    assert_eq!(dto.anno_count, Some(1));
    let snake: PhotoDto = serde_json::from_str(
        r#"{"id":"p2","object_key":"g1/p2.jpg","thumb_key":null,"categories_csv":null}"#,
    )
    .unwrap();
    assert_eq!(snake.categories_csv, None);
    // 本地投影：object_key/thumb_key/categories_csv 按回包直写；本地无行跳过。
    let pool = pool().await;
    db::photos::upsert_photos(&pool, &[photo_row("p1", "g1/root/p1.jpg")])
        .await
        .unwrap();
    project_moved_photo(&pool, &dto).await.unwrap();
    let row = db::photos::get_photo(&pool, "p1").await.unwrap().unwrap();
    assert_eq!(row.object_key.as_deref(), Some("g1/2026/p1.jpg"));
    assert_eq!(row.thumb_key.as_deref(), Some("g1/thumb/p1.jpg"));
    assert_eq!(row.categories_csv.as_deref(), Some("风景"));
    assert_eq!(row.album_id, None, "未涉及列不动（不回滚语义）");
    project_moved_photo(&pool, &snake).await.unwrap();
    assert!(db::photos::get_photo(&pool, "p2").await.unwrap().is_none());
}

/// 分类删侧本地收敛：同事务先清联结再删行；幂等 0 行不报错。
#[tokio::test]
async fn delete_category_local_clears_links_then_row() {
    let pool = pool().await;
    cache_categories(
        &pool,
        &[
            cat_dto("c1", "风景", None, 10, Some(2)),
            cat_dto("c2", "旅行", None, 20, None),
        ],
    )
    .await
    .unwrap();
    db::categories::link_category(&pool, "p1", "c1")
        .await
        .unwrap();
    db::categories::link_category(&pool, "p1", "c2")
        .await
        .unwrap();
    delete_category_local(&pool, "c1").await.unwrap();
    // c1 行消失、其联结清空；c2 行与联结不动。
    let ids: Vec<String> = local_categories(&pool)
        .await
        .unwrap()
        .into_iter()
        .map(|c| c.id)
        .collect();
    assert!(!ids.contains(&"c1".to_string()));
    assert!(ids.contains(&"c2".to_string()));
    let p1_cats = local_categories_by_photo(&pool, "p1").await.unwrap();
    assert_eq!(p1_cats.len(), 1);
    assert_eq!(p1_cats[0].id, "c2");
    // 二次删/删不存在：幂等不报错。
    delete_category_local(&pool, "c1").await.unwrap();
    delete_category_local(&pool, "ghost").await.unwrap();
}

/// 批量打标本地投影：unknown 集合跳过、其余幂等 link（服务端口径照抄，不超前）。
#[tokio::test]
async fn mark_projection_skips_unknown() {
    let pool = pool().await;
    cache_categories(&pool, &[cat_dto("c1", "风景", None, 10, None)])
        .await
        .unwrap();
    let ids = vec!["p1".to_string(), "p2".to_string(), "pX".to_string()];
    let unknown = vec!["pX".to_string()];
    // p1 新联结 1 行；p2 新联结 1 行；pX（unknown）跳过。
    assert_eq!(
        project_category_marks(&pool, "c1", &ids, &unknown)
            .await
            .unwrap(),
        2
    );
    let linked: Vec<String> = local_categories_by_photo(&pool, "p1")
        .await
        .unwrap()
        .into_iter()
        .map(|c| c.id)
        .collect();
    assert_eq!(linked, vec!["c1"]);
    // 幂等：二次投影 0 新行（INSERT OR IGNORE 复合 PK）。
    assert_eq!(
        project_category_marks(&pool, "c1", &ids, &unknown)
            .await
            .unwrap(),
        0
    );
    // unknown 局部文件不落本地联结（photo_categories 无 FK，不插 pX）。
    let px: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM photo_categories WHERE photo_id = 'pX'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(px, 0, "unknown id 不本地补 link");
    // 解单条：幂等，0 行不报错。
    db::categories::unlink_category(&pool, "p1", "c1")
        .await
        .unwrap();
    db::categories::unlink_category(&pool, "p1", "c1")
        .await
        .unwrap();
    assert!(local_categories_by_photo(&pool, "p1")
        .await
        .unwrap()
        .is_empty());
}

/// 标签缓存 + 照片标签投影：upsert+link 收敛；解绑回包剩余集合 upsert。
#[tokio::test]
async fn tag_cache_and_photo_tags_projection() {
    let pool = pool().await;
    cache_tags(
        &pool,
        &[tag_dto("t1", "海边", Some(1)), tag_dto("t2", "家庭", None)],
    )
    .await
    .unwrap();
    let listed = local_tags(&pool).await.unwrap();
    assert_eq!(
        listed.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(),
        vec!["t2", "t1"],
        "按 name,id 保序（db 仓储口径）"
    );
    // add_photo_tags 本地段：回包全量 tags upsert+link（幂等）。
    let all = vec![
        tag_dto("t1", "海边", Some(1)),
        tag_dto("t2", "家庭", Some(1)),
    ];
    project_photo_tags(&pool, "p1", &all).await.unwrap();
    let by_photo = local_tags_by_photo(&pool, "p1").await.unwrap();
    assert_eq!(by_photo.len(), 2);
    // 二次同集合：0 重复（幂等）。
    project_photo_tags(&pool, "p1", &all).await.unwrap();
    assert_eq!(local_tags_by_photo(&pool, "p1").await.unwrap().len(), 2);
    // remove 本地段：unlink + 剩余集合 upsert（解绑后剩 t2）。
    db::tags::unlink_tag(&pool, "p1", "t1").await.unwrap();
    project_photo_tags(&pool, "p1", &[tag_dto("t2", "家庭", Some(0))])
        .await
        .unwrap();
    let remaining = local_tags_by_photo(&pool, "p1").await.unwrap();
    assert_eq!(remaining.len(), 1);
    assert_eq!(remaining[0].id, "t2");
    // 标签删侧本地收敛：先清联结再删行，幂等。
    delete_tag_local(&pool, "t2").await.unwrap();
    assert!(local_tags_by_photo(&pool, "p1").await.unwrap().is_empty());
    assert_eq!(local_tags(&pool).await.unwrap().len(), 1);
    delete_tag_local(&pool, "t2").await.unwrap();
    delete_tag_local(&pool, "ghost").await.unwrap();
}

/// 标签清单/照片标签 DTO 双形态（List<Tag> 两种响应场景复用）。
#[test]
fn tag_dto_parses_both_cases() {
    let camel: Vec<TagDto> = serde_json::from_str(
        r#"[{"id":"t1","galleryId":"g1","name":"海边","createdAt":"2026-11-01T10:00:00.000Z","photoCount":3},
         {"id":"t2","galleryId":"g1","name":"家庭","createdAt":null,"photoCount":null}]"#,
    )
    .unwrap();
    assert_eq!(camel[0].gallery_id.as_deref(), Some("g1"));
    assert_eq!(camel[0].photo_count, Some(3));
    assert_eq!(camel[1].created_at, None);
    let snake: Vec<TagDto> =
        serde_json::from_str(r#"[{"id":"t3","gallery_id":"g1","name":"旅行","photo_count":0}]"#)
            .unwrap();
    assert_eq!(snake[0].photo_count, Some(0), "0 计数显式解析");
    let empty: Vec<TagDto> = serde_json::from_str("[]").unwrap();
    assert!(empty.is_empty(), "空 List<Tag> 可解析");
}

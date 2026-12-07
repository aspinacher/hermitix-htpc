#![cfg(test)]
use super::api::*;
use super::dto::*;
use super::mapping::*;
use crate::client::VisionClient;
use crate::client::VisionError;
use crate::db;
use sqlx::SqlitePool;

use crate::db::run_migrations;

async fn pool() -> SqlitePool {
    let pool = crate::db::connect("sqlite::memory:").await.unwrap();
    run_migrations(&pool).await.unwrap();
    pool
}

fn album_dto(id: &str, name: &str, photo_count: Option<i64>) -> AlbumDto {
    AlbumDto {
        id: id.to_string(),
        user_id: Some("u-1".to_string()),
        name: name.to_string(),
        created_at: Some("2026-11-01T10:00:00.000Z".to_string()),
        photo_count,
    }
}

fn photo_row(id: &str, album_id: Option<&str>) -> db::photos::PhotoRow {
    db::photos::PhotoRow {
        id: id.to_string(),
        object_key: Some(format!("vision/{id}.jpg")),
        file_size: Some(2048),
        width: Some(1920),
        height: Some(1080),
        format: Some("jpg".into()),
        taken_at: Some("2026-11-01T10:00:00.000Z".into()),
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
        favorite: false,
        album_id: album_id.map(Into::into),
        description: None,
        deleted: false,
        deleted_at: None,
        purge_after: None,
    }
}

/// AlbumDto 双形态解析：camelCase 实测载荷 + snake_case 盘点列别名同收。
#[tokio::test]
async fn album_dto_parses_both_cases() {
    let camel: AlbumDto = serde_json::from_str(
        r#"{"id":"a1","userId":"u1","name":"旅行","createdAt":"2026-11-01T10:00:00.000Z","photoCount":3}"#,
    )
    .unwrap();
    assert_eq!(camel.id, "a1");
    assert_eq!(camel.user_id.as_deref(), Some("u1"));
    assert_eq!(camel.photo_count, Some(3));
    let snake: AlbumDto = serde_json::from_str(
        r#"{"id":"a2","user_id":"u1","name":"家庭","created_at":null,"photo_count":null}"#,
    )
    .unwrap();
    assert_eq!(snake.photo_count, None, "photoCount 可空");
    assert_eq!(snake.created_at, None);
}

/// 相册照片实体（List<Photo>）双形态解析（albums/{id}/photos GET；D-VIS-03 已修复属主 403）。
#[tokio::test]
async fn album_photo_dto_parses_both_cases() {
    let camel: Vec<AlbumPhotoDto> = serde_json::from_str(
        r#"[{"id":"p1","userId":"u1","objectKey":"vision/p1.jpg","fileSize":2048,
         "width":1920,"height":1080,"format":"jpg","takenAt":"2026-11-01T10:00:00.000Z",
         "createdAt":"2026-11-01T10:00:01.000Z","thumbKey":"thumb-p1","galleryId":"g1",
         "contentHash":"abc","categoriesCsv":"风景","tagsCsv":"海边","annoCount":2}]"#,
    )
    .unwrap();
    assert_eq!(camel.len(), 1);
    assert_eq!(camel[0].object_key.as_deref(), Some("vision/p1.jpg"));
    assert_eq!(camel[0].categories_csv.as_deref(), Some("风景"));
    assert_eq!(camel[0].anno_count, Some(2));
    let snake: Vec<AlbumPhotoDto> = serde_json::from_str(
        r#"[{"id":"p2","object_key":"vision/p2.jpg","file_size":10,"categories_csv":null,
         "tags_csv":null,"anno_count":0}]"#,
    )
    .unwrap();
    assert_eq!(snake[0].file_size, Some(10));
    assert_eq!(snake[0].anno_count, Some(0), "anno_count=0 显式值应解析");
}

/// 加照片回包 `{albumId,photoId,alreadyLinked}` 双形态（alreadyLinked 幂等语义）。
#[tokio::test]
async fn album_photo_link_dto_parses_both_cases() {
    let first: AlbumPhotoLinkDto =
        serde_json::from_str(r#"{"albumId":"a1","photoId":"p1","alreadyLinked":false}"#).unwrap();
    assert_eq!(first.album_id, "a1");
    assert!(!first.already_linked);
    let again: AlbumPhotoLinkDto =
        serde_json::from_str(r#"{"album_id":"a1","photo_id":"p1","already_linked":true}"#).unwrap();
    assert!(again.already_linked, "重复 add 幂等命中 uk 唯一索引");
    let no_flag: AlbumPhotoLinkDto =
        serde_json::from_str(r#"{"albumId":"a1","photoId":"p1"}"#).unwrap();
    assert!(
        !no_flag.already_linked,
        "alreadyLinked 缺失按 false（默认）"
    );
}

/// 相册 name 本地先行拦截：空/纯空白、超 255、csv 分隔符（;; 与单竖线）三条全覆盖。
#[test]
fn album_name_body_validation() {
    let ok = |name: &str| AlbumNameBody { name: name.into() }.validate();
    assert!(
        matches!(ok(""), Err(VisionError::Validation(_))),
        "空串拦截"
    );
    assert!(
        matches!(ok("   "), Err(VisionError::Validation(_))),
        "纯空白拦截"
    );
    assert!(
        matches!(ok("a;;b"), Err(VisionError::Validation(_))),
        ";; 拦截"
    );
    assert!(
        matches!(ok("a|b"), Err(VisionError::Validation(_))),
        "单竖线拦截"
    );
    assert!(
        matches!(ok(&"x".repeat(256)), Err(VisionError::Validation(_))),
        "超长拦截"
    );
    assert!(ok("2026 春游").is_ok(), "普通名放行");
    assert!(ok(&"x".repeat(255)).is_ok(), "255 字符边界放行");
    // 序列化形态：body 恒 {name}（无其他字段外溢）。
    assert_eq!(
        serde_json::to_value(AlbumNameBody {
            name: "旅行".into()
        })
        .unwrap(),
        serde_json::json!({"name": "旅行"})
    );
}

/// 图库 name 本地预检：空、路径分隔符（/ 与 \）、.. 三条（物理目录语义）。
#[test]
fn gallery_name_body_validation() {
    let ok = |name: &str| GalleryNameBody { name: name.into() }.validate();
    assert!(matches!(ok(""), Err(VisionError::Validation(_))));
    assert!(
        matches!(ok("a/b"), Err(VisionError::Validation(_))),
        "正斜杠拦截"
    );
    assert!(
        matches!(ok("a\\b"), Err(VisionError::Validation(_))),
        "反斜杠拦截"
    );
    assert!(
        matches!(ok(".."), Err(VisionError::Validation(_))),
        ".. 拦截"
    );
    assert!(
        matches!(ok("a..b"), Err(VisionError::Validation(_))),
        "含 .. 即拦截"
    );
    assert!(ok("家庭相册").is_ok(), "普通名放行");
    assert_eq!(
        serde_json::to_value(GalleryNameBody { name: "g".into() }).unwrap(),
        serde_json::json!({"name": "g"})
    );
}

/// 成员 body：userId 必填、role ∈ owner/editor/viewer（越界本地拦截）。
#[test]
fn gallery_member_body_role_bounds() {
    let ok = |user_id: &str, role: &str| {
        GalleryMemberBody {
            user_id: user_id.into(),
            role: role.into(),
        }
        .validate()
    };
    assert!(ok("u2", "owner").is_ok());
    assert!(ok("u2", "editor").is_ok());
    assert!(ok("u2", "viewer").is_ok());
    assert!(
        matches!(ok("", "owner"), Err(VisionError::Validation(_))),
        "空 userId 拦截"
    );
    assert!(
        matches!(ok("u2", "admin"), Err(VisionError::Validation(_))),
        "越界 role 拦截"
    );
    assert!(
        matches!(ok("u2", ""), Err(VisionError::Validation(_))),
        "空 role 拦截"
    );
    // 序列化形态：body 恒 {userId,role}（camelCase）。
    assert_eq!(
        serde_json::to_value(GalleryMemberBody {
            user_id: "u2".into(),
            role: "viewer".into(),
        })
        .unwrap(),
        serde_json::json!({"userId": "u2", "role": "viewer"})
    );
}

/// 删库回包双形态解析（`{deleted:bool,id,filesDeleted}` 与 `{deleted:id,filesDeleted}`）
/// + 确认票据当前版本门。
#[test]
fn gallery_delete_result_and_ack() {
    let bool_form: GalleryDeleteResultDto =
        serde_json::from_str(r#"{"deleted":true,"id":"g1","filesDeleted":false}"#).unwrap();
    assert!(bool_form.deleted_ok());
    assert_eq!(bool_form.deleted_gallery_id(), Some("g1"));
    assert!(!bool_form.files_deleted);
    let id_form: GalleryDeleteResultDto =
        serde_json::from_str(r#"{"deleted":"g2","filesDeleted":true}"#).unwrap();
    assert!(id_form.deleted_ok());
    assert_eq!(id_form.deleted_gallery_id(), Some("g2"));
    assert!(id_form.files_deleted, "filesDeleted=true=连带物理清理对象");
    // 确认票据：当前版本可取、旧版本显式失效（D-VIS-02 确认加强不替代恢复）。
    let ack = GalleryDeleteAck::new(false);
    assert!(ack.is_current());
    let stale = GalleryDeleteAck {
        files_deleted: false,
        notice_version: GALLERY_DELETE_NOTICE_VERSION - 1,
    };
    assert!(!stale.is_current(), "旧版提示文案票据显式失效");
}

/// 移成员回包双形态解析（`{removed:bool,member}` 与 `{removed:member}`）。
#[test]
fn gallery_member_remove_dto_parses_both_cases() {
    let bool_form: GalleryMemberRemoveDto =
        serde_json::from_str(r#"{"removed":true,"member":"u2"}"#).unwrap();
    assert!(bool_form.removed_ok());
    assert_eq!(bool_form.removed_member(), Some("u2"));
    let id_form: GalleryMemberRemoveDto = serde_json::from_str(r#"{"removed":"u3"}"#).unwrap();
    assert!(id_form.removed_ok());
    assert_eq!(id_form.removed_member(), Some("u3"));
    // 空 id 形态收敛为未成立（禁把空串当成功）。
    let empty_id: GalleryMemberRemoveDto = serde_json::from_str(r#"{"removed":""}"#).unwrap();
    assert!(!empty_id.removed_ok());
}

/// 相册缓存投影往返：cache_albums → local_albums 可见；cache_album 幂等不增生。
#[tokio::test]
async fn cache_albums_projection_roundtrip() {
    let pool = pool().await;
    let dtos = vec![
        album_dto("a1", "2026 春游", Some(2)),
        album_dto("a2", "家庭", None),
    ];
    assert_eq!(cache_albums(&pool, &dtos).await.unwrap(), 2);
    let listed = local_albums(&pool).await.unwrap();
    assert_eq!(
        listed.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(),
        vec!["a1", "a2"],
        "按 name,id 保序（db 仓储口径）"
    );
    // create/rename 回包同调用 upsert：幂等。
    cache_album(&pool, &album_dto("a1", "2026 春游改名", Some(3)))
        .await
        .unwrap();
    assert_eq!(local_albums(&pool).await.unwrap().len(), 2);
    assert_eq!(local_albums(&pool).await.unwrap()[0].name, "2026 春游改名");
}

/// 相册删侧本地收敛：同事务先清归属（photos.album_id 置空）再删行；幂等。
#[tokio::test]
async fn remove_album_local_clears_membership_then_row() {
    let pool = pool().await;
    cache_albums(
        &pool,
        &[album_dto("a1", "春游", None), album_dto("a2", "家庭", None)],
    )
    .await
    .unwrap();
    db::photos::upsert_photos(
        &pool,
        &[photo_row("p1", Some("a1")), photo_row("p2", Some("a2"))],
    )
    .await
    .unwrap();
    remove_album_local(&pool, "a1").await.unwrap();
    // 收敛后：相册行消失；该相册照片归属置空；其他相册归属不动。
    let ids: Vec<String> = local_albums(&pool)
        .await
        .unwrap()
        .into_iter()
        .map(|a| a.id)
        .collect();
    assert!(!ids.contains(&"a1".to_string()));
    assert!(ids.contains(&"a2".to_string()));
    let p1 = db::photos::get_photo(&pool, "p1").await.unwrap().unwrap();
    assert!(p1.album_id.is_none(), "清归属后 album_id 置空");
    let p2 = db::photos::get_photo(&pool, "p2").await.unwrap().unwrap();
    assert_eq!(p2.album_id.as_deref(), Some("a2"), "他相册归属不动");
    assert!(local_album_photos(&pool, "a1").await.unwrap().is_empty());
    // 二次删/删不存在：幂等 0 行不报错。
    remove_album_local(&pool, "a1").await.unwrap();
    remove_album_local(&pool, "ghost").await.unwrap();
}

/// 加/移照片本地投影：album_id 回写；仅当仍指向该相册时置空（防误清新归属）。
#[tokio::test]
async fn album_link_projection_roundtrip() {
    let pool = pool().await;
    db::photos::upsert_photos(
        &pool,
        &[photo_row("p1", Some("a1")), photo_row("p2", Some("a2"))],
    )
    .await
    .unwrap();
    // 加：本地行 album_id 回写为 a1；本地无行（p9）跳过投影不报错。
    project_album_link(&pool, "p1", Some("a1")).await.unwrap();
    assert_eq!(
        db::photos::get_photo(&pool, "p1")
            .await
            .unwrap()
            .unwrap()
            .album_id
            .as_deref(),
        Some("a1")
    );
    project_album_link(&pool, "p9", Some("a1")).await.unwrap();
    assert!(db::photos::get_photo(&pool, "p9").await.unwrap().is_none());
    // 移：仍指向 a1 → 置空；指向别处（a2）的行不动（幂等防误清）。
    project_album_unlink(&pool, "p1", "a1").await.unwrap();
    assert!(db::photos::get_photo(&pool, "p1")
        .await
        .unwrap()
        .unwrap()
        .album_id
        .is_none());
    project_album_unlink(&pool, "p2", "a1").await.unwrap();
    assert_eq!(
        db::photos::get_photo(&pool, "p2")
            .await
            .unwrap()
            .unwrap()
            .album_id
            .as_deref(),
        Some("a2"),
        "移出 a1 时 a2 归属不动"
    );
    project_album_unlink(&pool, "p2", "a2").await.unwrap();
    assert!(db::photos::get_photo(&pool, "p2")
        .await
        .unwrap()
        .unwrap()
        .album_id
        .is_none());
    project_album_unlink(&pool, "ghost", "a1").await.unwrap();
}

/// 删库票据 files_deleted → query deleteFiles 透传（D20 回归直击）：
/// mockito match_query 正则强制 query 必须含 deleteFiles=true/false——
/// 修复前 URL 无 query，正则不中→501→Internal→测试失败。
#[tokio::test]
async fn delete_gallery_forwards_delete_files_flag() {
    use mockito::Matcher;
    for files in [true, false] {
        let mut server = mockito::Server::new_async().await;
        server
            .mock("DELETE", "/api/vision/gallery/g1")
            .match_query(Matcher::Regex(format!(
                "deleteFiles={}",
                if files { "true" } else { "false" }
            )))
            .with_status(200)
            .with_body(if files {
                r#"{"code":"ok","message":"","traceId":"t1","data":{"deleted":"g1","filesDeleted":true}}"#
            } else {
                r#"{"code":"ok","message":"","traceId":"t1","data":{"deleted":"g1","filesDeleted":false}}"#
            })
            .expect(1)
            .create();
        let client = VisionClient::connect(server.url().as_str()).await.unwrap();
        client
            .tokens()
            .apply("at-test".into(), None, 3600, None)
            .await;
        let ack = GalleryDeleteAck::new(files);
        let dto = delete_gallery(&client, "g1", &ack).await.unwrap();
        assert!(dto.deleted_ok());
        assert_eq!(dto.deleted_gallery_id(), Some("g1"));
        assert_eq!(dto.files_deleted, files, "回包 filesDeleted 与票据一致");
        // 旧版票据仍显式拒绝（不触网）。
        let stale = GalleryDeleteAck {
            files_deleted: files,
            notice_version: 0,
        };
        assert!(matches!(
            delete_gallery(&client, "g1", &stale).await.unwrap_err(),
            VisionError::Validation(_)
        ));
    }
}

/// VIS-23 编排：选择集预检（空集/空白 id 拒绝）+ 保序去重 + 失败续跑汇总。
#[tokio::test]
async fn batch_precheck_dedup_and_continue_on_failure() {
    // 预检：空集拒绝。
    assert!(matches!(
        run_batch(&PhotoSelection::new(vec![]), |_| async { Ok(()) })
            .await
            .unwrap_err(),
        VisionError::Validation(_)
    ));
    // 预检：空白 photoId 拒绝。
    assert!(matches!(
        run_batch(
            &PhotoSelection::new(vec!["p1".into(), "  ".into()]),
            |_| async { Ok(()) }
        )
        .await
        .unwrap_err(),
        VisionError::Validation(_)
    ));
    // 归一：保序去重（p2 重复只走一趟）。
    let sel = PhotoSelection::new(vec!["p1".into(), "p2".into(), "p1".into()]);
    assert_eq!(sel.normalized().unwrap(), vec!["p1", "p2"]);
    // 失败续跑：p2 失败不中断 p3；汇总计数+逐项结果。
    let sel = PhotoSelection::new(vec!["p1".into(), "p2".into(), "p3".into()]);
    let summary = run_batch(&sel, |id: String| async move {
        if id == "p2" {
            Err(VisionError::Forbidden)
        } else {
            Ok(())
        }
    })
    .await
    .unwrap();
    assert_eq!(summary.ok, 2);
    assert_eq!(summary.failed, 1);
    assert!(!summary.is_all_ok());
    assert_eq!(summary.outcomes.len(), 3, "逐项结果保留顺序");
    assert!(summary.outcomes[0].is_ok());
    assert!(!summary.outcomes[1].is_ok());
    assert!(matches!(
        summary.outcomes[1].error,
        Some(VisionError::Forbidden)
    ));
    assert!(summary.outcomes[2].is_ok());
    assert_eq!(summary.outcomes[2].photo_id, "p3");
    // 全成功汇总。
    let all = run_batch(&sel, |_| async { Ok(()) }).await.unwrap();
    assert!(all.is_all_ok());
    assert_eq!((all.ok, all.failed), (3, 0));
}

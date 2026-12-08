#![cfg(test)]
#[allow(unused_imports)]
use super::*;
#[allow(unused_imports)]
use crate::client::{VisionClient, VisionError};
#[allow(unused_imports)]
use crate::db;
#[allow(unused_imports)]
use crate::timeline::PhotoDto;
#[allow(unused_imports)]
use hermitix_net::download::{DownloadEngine, DownloadId, DownloadPriority, DownloadTask};
#[allow(unused_imports)]
use hermitix_net::Queue;
#[allow(unused_imports)]
use serde::{Deserialize, Serialize};
#[allow(unused_imports)]
use serde_json::json;
#[allow(unused_imports)]
use sqlx::SqlitePool;
#[allow(unused_imports)]
use std::path::Path;
#[allow(unused_imports)]
use std::sync::Arc;

#[allow(unused_imports)]
use super::*;
#[allow(unused_imports)]
use crate::db::run_migrations;

async fn pool() -> SqlitePool {
    let pool = crate::db::connect("sqlite::memory:").await.unwrap();
    run_migrations(&pool).await.unwrap();
    pool
}

fn photo_row(id: &str) -> db::photos::PhotoRow {
    db::photos::PhotoRow {
        id: id.to_string(),
        object_key: Some(format!("vision/{id}.jpg")),
        file_size: Some(2048),
        width: Some(1920),
        height: Some(1080),
        format: Some("jpg".to_string()),
        taken_at: Some("2026-11-01T10:00:00.000Z".to_string()),
        thumb_key: Some(format!("thumb-{id}")),
        categories_csv: None,
        anno_count: 1,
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

/// Annotation DTO 双轨：region 平铺归一化 0..1 四字段（camelCase + snake alias 同收）；
/// 缺省 region 归零、时间列可空。
#[tokio::test]
async fn annotation_dto_parses_flat_region_both_cases() {
    let camel: AnnotationDto = serde_json::from_str(
        r#"{"id":"a1","photoId":"p1","userId":"u1","body":"海边落日","regionX":0.1,"regionY":0.2,
            "regionW":0.3,"regionH":0.4,"createdAt":"2026-11-01T10:00:00.000Z",
            "updatedAt":"2026-11-01T10:00:00.000Z"}"#,
    )
    .unwrap();
    assert_eq!(camel.id, "a1");
    assert_eq!(camel.photo_id, "p1");
    assert_eq!(camel.body.as_deref(), Some("海边落日"));
    assert_eq!(camel.region_x, 0.1);
    assert_eq!(camel.region_y, 0.2);
    assert_eq!(camel.region_w, 0.3);
    assert_eq!(camel.region_h, 0.4);
    let snake: AnnotationDto = serde_json::from_str(
        r#"{"id":"a2","photo_id":"p1","body":"raw","region_x":0.5,"region_y":0.5,
            "region_w":0.25,"region_h":0.25}"#,
    )
    .unwrap();
    assert_eq!(snake.region_w, 0.25);
    assert_eq!(snake.region_h, 0.25);
    assert!(snake.user_id.is_none() && snake.created_at.is_none());
    // 缺省 region/body：零值/None（服务端字段可缺）。
    let bare: AnnotationDto = serde_json::from_str(r#"{"id":"a3","photoId":"p1"}"#).unwrap();
    assert_eq!(bare.region_x, 0.0);
    assert!(bare.body.is_none());
}

/// photo/{id} 聚合详情：{photo,categories[],annotations[]}；无 description 字段
/// （T-VIS-05 实证——缺省不影响解析）。
#[tokio::test]
async fn photo_detail_dto_parses_aggregate() {
    let raw = r##"{"photo":{"id":"p1","objectKey":"vision/a.jpg","fileSize":2048,
            "takenAt":"2026-11-01T09:30:00.000Z","thumbKey":"thumb-p1","annoCount":1},
        "categories":[{"id":"c1","name":"旅行","color":"#f00","sort":2},
            {"id":"c2","name":"家庭"}],
        "annotations":[{"id":"a1","photoId":"p1","body":"解说一","regionX":0,"regionY":0,
            "regionW":1,"regionH":1}]}"##;
    let detail: PhotoDetailDto = serde_json::from_str(raw).expect("聚合详情应可解析");
    assert_eq!(detail.photo.id, "p1");
    assert_eq!(detail.photo.object_key.as_deref(), Some("vision/a.jpg"));
    assert_eq!(detail.categories.len(), 2);
    assert_eq!(detail.categories[0].name.as_deref(), Some("旅行"));
    assert_eq!(detail.categories[0].color.as_deref(), Some("#f00"));
    assert!(detail.categories[1].color.is_none(), "可选列可缺");
    assert_eq!(detail.annotations.len(), 1);
    assert_eq!(detail.annotations[0].body.as_deref(), Some("解说一"));
}

/// thumb presign 回包：camelCase 四字段 + snake alias；TTL 900s 读数（只读）。
/// D22：`thumb` 服务端实证为布尔（thumbKey 存在性=url 直链指向），非对象键串。
#[tokio::test]
async fn thumb_presign_dto_parses() {
    let camel: ThumbPresignDto = serde_json::from_str(
        r#"{"photoId":"p1","thumb":true,"url":"https://s3.example/b/k?sig=SECRET",
            "expiresInSeconds":900}"#,
    )
    .unwrap();
    assert_eq!(camel.photo_id.as_deref(), Some("p1"));
    assert_eq!(camel.thumb, Some(true));
    assert!(camel.is_thumb_key(), "thumb=true=url 指向 thumbKey");
    assert!(camel.url.contains("X-Amz") || camel.url.contains("sig=SECRET"));
    assert_eq!(camel.expires_in_seconds, Some(900));
    assert!(camel.expires_in_seconds.unwrap_or(0) <= THUMB_TTL_SECONDS);
    let snake: ThumbPresignDto = serde_json::from_str(
        r#"{"photo_id":"p1","thumb":false,"url":"https://s3.example/b/k2?sig=X",
            "expires_in_seconds":900}"#,
    )
    .unwrap();
    assert_eq!(snake.photo_id.as_deref(), Some("p1"));
    assert_eq!(snake.expires_in_seconds, Some(THUMB_TTL_SECONDS));
    assert!(!snake.is_thumb_key(), "thumb=false=url 已回落 objectKey");
    // 字段缺失按保守回落（false）不炸。
    let bare: ThumbPresignDto =
        serde_json::from_str(r#"{"url":"https://s3.example/b/k3?sig=X"}"#).unwrap();
    assert_eq!(bare.thumb, None);
    assert!(!bare.is_thumb_key());
}

/// 新建请求体 serde（camelCase region 四字段）+ 本地预检两边界（body 上限/region 0..1）。
#[tokio::test]
async fn annotation_create_body_serde_and_validate() {
    let body = AnnotationCreateBody {
        body: "标注一".into(),
        region_x: 0.25,
        region_y: 0.5,
        region_w: 0.5,
        region_h: 0.25,
    };
    assert_eq!(
        serde_json::to_value(&body).unwrap(),
        serde_json::json!({
            "body": "标注一",
            "regionX": 0.25, "regionY": 0.5, "regionW": 0.5, "regionH": 0.25
        }),
        "region 平铺四字段（禁嵌套 {{x,y,w,h}}）"
    );
    assert!(body.validate().is_ok());
    // payload JSON（本地缓存行）含 body + 平铺 region。
    let payload: serde_json::Value = serde_json::from_str(&body.payload_json()).unwrap();
    assert_eq!(payload["body"], "标注一");
    assert_eq!(payload["regionW"], 0.5);
    // body 超 60000 字节拦截。
    let huge = AnnotationCreateBody {
        body: "x".repeat(MAX_ANNOTATION_BODY_BYTES + 1),
        ..body.clone()
    };
    assert!(matches!(huge.validate(), Err(VisionError::Validation(_))));
    assert!(
        AnnotationCreateBody {
            body: "y".repeat(MAX_ANNOTATION_BODY_BYTES),
            ..body.clone()
        }
        .validate()
        .is_ok(),
        "恰好等于上限放行"
    );
    // region 越界拦截（0..1 归一化四字段逐一校验）。
    for bad in [
        AnnotationCreateBody {
            region_x: -0.01,
            ..body.clone()
        },
        AnnotationCreateBody {
            region_y: 1.5,
            ..body.clone()
        },
        AnnotationCreateBody {
            region_w: 2.0,
            ..body.clone()
        },
        AnnotationCreateBody {
            region_h: -1.0,
            ..body.clone()
        },
    ] {
        assert!(matches!(bad.validate(), Err(VisionError::Validation(_))));
    }
}

/// 更新请求体**只放 body**（region 不可改——结构上禁传；盘点 annotation PUT 行）。
#[test]
fn annotation_update_body_only_body() {
    let body = AnnotationUpdateBody {
        body: "改后正文".into(),
    };
    assert_eq!(
        serde_json::to_value(&body).unwrap(),
        serde_json::json!({"body": "改后正文"})
    );
}

/// VIS-12 视图态：90° 步进归一 %360、翻转切换、缩放钳制、平移累加、复位。
#[test]
fn transform_rotate_flip_zoom_pan_reset() {
    let mut t = ViewerTransform::identity();
    assert_eq!(t.rotation_deg, 0);
    assert_eq!(t.zoom, 1.0);
    t.rotate_cw();
    t.rotate_cw();
    assert_eq!(t.rotation_deg, 180);
    t.rotate_cw();
    t.rotate_cw();
    assert_eq!(t.rotation_deg, 0, "四次 90° 回零（归一余数）");
    t.rotate_ccw();
    assert_eq!(t.rotation_deg, 270);
    t.toggle_flip_h();
    t.toggle_flip_h();
    assert!(!t.flip_h, "双次切换回原");
    t.toggle_flip_v();
    assert!(t.flip_v);
    // 缩放连乘 + 钳制（超下限/上限截断）。
    t.zoom_by(2.0);
    t.zoom_by(2.0);
    t.zoom_by(2.0);
    assert_eq!(t.zoom, MAX_ZOOM);
    t.zoom_by(0.001);
    assert_eq!(t.zoom, MIN_ZOOM);
    // D21：非有限倍率整体 no-op（NaN 不污染、inf 不越界）。
    t.zoom_by(f32::NAN);
    assert_eq!(
        t.zoom, MIN_ZOOM,
        "NaN 倍率 no-op（clamp 对 NaN 返 NaN 会永久污染）"
    );
    t.zoom_by(f32::INFINITY);
    assert_eq!(t.zoom, MIN_ZOOM, "inf 倍率 no-op");
    t.zoom_by(2.0);
    assert_eq!(t.zoom, 0.5, "no-op 后续连乘恢复正常");
    // 平移累加。
    t.pan_by(0.1, -0.2);
    t.pan_by(0.05, 0.05);
    assert!((t.pan_x - 0.15).abs() < f32::EPSILON);
    assert!((t.pan_y - -0.15).abs() < f32::EPSILON);
    // 复位全清。
    t.reset();
    assert_eq!(t, ViewerTransform::identity());
}

/// 本地批注缓存往返：insert（kind/payload）→ local_annotations 行视图解析
/// → 软删后 list 隐藏；payload 非合法 JSON 容错不炸。
#[tokio::test]
async fn local_annotation_cache_roundtrip() {
    let pool = pool().await;
    let payload = serde_json::json!({
        "body": "解说全文", "regionX": 0.1, "regionY": 0.2, "regionW": 0.3, "regionH": 0.4
    })
    .to_string();
    db::annotations::insert_annotation(&pool, "a1", "p1", "text", &payload)
        .await
        .unwrap();
    db::annotations::insert_annotation(
        &pool,
        "a2",
        "p1",
        "text",
        "not-json-is-still-inserted-by-db",
    )
    .await
    .ok();
    let listed = local_annotations(&pool, "p1").await.unwrap();
    assert_eq!(
        listed.len(),
        1,
        "仅合法 payload 行入列（db 层 validate 拒绝第二行）"
    );
    assert_eq!(listed[0].id, "a1");
    assert_eq!(listed[0].body.as_deref(), Some("解说全文"));
    assert!((listed[0].region_x - 0.1).abs() < f64::EPSILON);
    assert!((listed[0].region_h - 0.4).abs() < f64::EPSILON);
    // 软删后本地 list 不含（get 仍可见，回收/审计视角归 db 层）。
    db::annotations::soft_delete_annotation(&pool, "a1")
        .await
        .unwrap();
    assert!(local_annotations(&pool, "p1").await.unwrap().is_empty());
    // 兜底正文解析：合法/非法/空白。
    assert_eq!(body_from_payload(&payload).as_deref(), Some("解说全文"));
    assert_eq!(body_from_payload("{oops"), None);
    assert_eq!(body_from_payload("{}"), None);
    assert_eq!(body_from_payload(r#"{"body":"   "}"#), None, "纯空白无正文");
}

/// 信息面板往返：load_info_panel → write_exif_local/set_favorite_local → 重读一致
/// （T-VIS-04：EXIF 六列 + favorite 服务端不承载，本地 db 承接）。
#[tokio::test]
async fn info_panel_exif_favorite_roundtrip() {
    let pool = pool().await;
    db::photos::upsert_photos(&pool, &[photo_row("p1")])
        .await
        .unwrap();
    let panel = load_info_panel(&pool, "p1").await.unwrap().expect("应读到");
    assert_eq!(panel.width, Some(1920));
    assert_eq!(panel.taken_at.as_deref(), Some("2026-11-01T10:00:00.000Z"));
    assert!(!panel.favorite && panel.camera.is_none());
    // 缓存 miss → None。
    assert!(load_info_panel(&pool, "nope").await.unwrap().is_none());
    // EXIF 六列本地写（部分列留 NULL）+ favorite 置顶。
    let exif = db::photos::ExifWrite {
        camera: Some("Sony A7IV".into()),
        lens: Some("FE 24-70".into()),
        iso: Some(800),
        aperture: Some("f/2.8".into()),
        shutter: Some("1/125".into()),
        gps: None,
    };
    assert_eq!(write_exif_local(&pool, "p1", &exif).await.unwrap(), 1);
    assert_eq!(set_favorite_local(&pool, "p1", true).await.unwrap(), 1);
    let again = load_info_panel(&pool, "p1").await.unwrap().unwrap();
    assert_eq!(again.camera.as_deref(), Some("Sony A7IV"));
    assert_eq!(again.iso, Some(800));
    assert_eq!(again.shutter.as_deref(), Some("1/125"));
    assert!(again.gps.is_none(), "缺失列保留 NULL");
    assert!(again.favorite);
    // 不存在 id：两写均 0 行。
    assert_eq!(write_exif_local(&pool, "nope", &exif).await.unwrap(), 0);
    assert_eq!(set_favorite_local(&pool, "nope", true).await.unwrap(), 0);
}

/// VIS-16 解说兜底组成：annotations body 全文（空/纯空白跳过）；detail 无
/// description 字段（T-VIS-05）——不臆造 caption 端点。
#[tokio::test]
async fn captions_from_detail_composition() {
    let raw = r#"{"photo":{"id":"p1"},
        "categories":[],
        "annotations":[
            {"id":"a1","photoId":"p1","body":"第一段解说"},
            {"id":"a2","photoId":"p1","body":"   "},
            {"id":"a3","photoId":"p1"},
            {"id":"a4","photoId":"p1","body":"第二段解说"}
        ]}"#;
    let detail: PhotoDetailDto = serde_json::from_str(raw).unwrap();
    assert_eq!(
        captions_from_detail(&detail),
        vec!["第一段解说".to_string(), "第二段解说".to_string()]
    );
    let empty: PhotoDetailDto = serde_json::from_str(r#"{"photo":{"id":"p1"}}"#).unwrap();
    assert!(captions_from_detail(&empty).is_empty());
}

/// 本地解说兜底读（断网放映/查看器消费；annotations 升序拼接）。
#[tokio::test]
async fn local_captions_joins_bodies_in_order() {
    let pool = pool().await;
    let payload = |b: &str| {
        serde_json::json!({"body": b, "regionX": 0.0, "regionY": 0.0, "regionW": 1.0, "regionH": 1.0})
            .to_string()
    };
    db::annotations::insert_annotation(&pool, "a1", "p1", "text", &payload("解说甲"))
        .await
        .unwrap();
    db::annotations::insert_annotation(&pool, "a2", "p1", "text", &payload("解说乙"))
        .await
        .unwrap();
    db::annotations::insert_annotation(&pool, "a3", "p2", "text", &payload("别张的"))
        .await
        .unwrap();
    assert_eq!(
        local_captions(&pool, "p1").await.unwrap(),
        vec!["解说甲".to_string(), "解说乙".to_string()]
    );
    assert!(local_captions(&pool, "ghost").await.unwrap().is_empty());
}

/// VIS-11 字节拉取链路（submit_byte_download）正例：presign→DownloadEngine 提交→
/// mock 下载端点回 JPEG 字节→轮询至 Done→dest 文件落地（sha256_expect=None 免校验）。
#[tokio::test]
async fn submit_byte_download_roundtrip_writes_dest_file() {
    let mut server = mockito::Server::new_async().await;
    let jpeg: Vec<u8> = vec![0xFF, 0xD8, 0xFF, 0xE0, 0x01, 0x02, 0x03, 0xFF, 0xD9];
    let download_path = "/blob/p1/original.jpg";
    let dl = server
        .mock("GET", download_path)
        .with_status(200)
        .with_body(jpeg.clone())
        .create_async()
        .await;
    let presign_body = json!({
        "code": "ok",
        "message": "",
        "data": { "photo_id": "p1", "url": format!("{}{}", server.url(), download_path) },
    });
    let ps = server
        .mock("GET", "/api/vision/photo/p1/thumb?full=true")
        .with_status(200)
        .with_body(presign_body.to_string())
        .create_async()
        .await;
    let client = VisionClient::connect(server.url().as_str())
        .await
        .expect("client");
    client
        .tokens()
        .apply(
            "at-test".into(),
            Some("rt-test".into()),
            3600,
            Some(hermitix_net::UserInfo {
                user_id: "u1".into(),
                username: "tester".into(),
                ..Default::default()
            }),
        )
        .await;
    let engine = Arc::new(DownloadEngine::new(0).expect("engine"));
    // 临时目录政策（2026-11-29 硬规则）：禁 OS 临时目录，走 hermitix-core::tmp
    // 政策目录；unique(tag) 已代建目录且并行/重复运行互不踩踏。
    // （2026-12-09 修复：原用 std::env::temp_dir() 触发 xtask R8 违规。）
    let dest_dir = hermitix_core::tmp::unique("vis-submit-byte-test");
    std::fs::create_dir_all(&dest_dir).unwrap();
    let dest = dest_dir.join("p1-original.jpg");
    let _ = std::fs::remove_file(&dest);
    let id = submit_byte_download(&client, &engine, "p1", &dest, true, None)
        .await
        .expect("submit");
    for _ in 0..100 {
        if let Some(p) = engine.status(id).await {
            if matches!(p.state, hermitix_net::download::DownloadState::Done) {
                break;
            }
            if matches!(p.state, hermitix_net::download::DownloadState::Failed(_)) {
                panic!("下载失败: {:?}", p.state);
            }
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    let p = engine.status(id).await.expect("progress");
    assert!(
        matches!(p.state, hermitix_net::download::DownloadState::Done),
        "state={:?}",
        p.state
    );
    assert!(p.sha256_ok, "无期望值时应置 true");
    let written = std::fs::read(&dest).expect("dest 文件应存在");
    assert_eq!(written, jpeg);
    ps.assert_async().await;
    dl.assert_async().await;
    let _ = std::fs::remove_file(&dest);
}

/// VIS-11 字节拉取链路反例：presign 端点返回错误信封（Host code!=ok）→
/// VisionError 传播（不提交下载任务）。
#[tokio::test]
async fn submit_byte_download_presign_error_propagates() {
    let mut server = mockito::Server::new_async().await;
    let err_body = json!({ "code": "NOT_FOUND", "message": "无此照片", "data": null });
    let ps = server
        .mock("GET", "/api/vision/photo/ghost/thumb?full=true")
        .with_status(200)
        .with_body(err_body.to_string())
        .create_async()
        .await;
    let client = VisionClient::connect(server.url().as_str())
        .await
        .expect("client");
    client
        .tokens()
        .apply(
            "at-test".into(),
            Some("rt-test".into()),
            3600,
            Some(hermitix_net::UserInfo {
                user_id: "u1".into(),
                username: "tester".into(),
                ..Default::default()
            }),
        )
        .await;
    let engine = Arc::new(DownloadEngine::new(0).expect("engine"));
    // 反例路径只需**不存在**的目标：政策目录下取一个未创建的文件即可
    // （禁 OS 临时目录，xtask R8）。
    let dest = hermitix_core::tmp::unique("vis-submit-byte-ghost").join("ghost.jpg");
    let result = submit_byte_download(&client, &engine, "ghost", &dest, true, None).await;
    assert!(result.is_err(), "presign 错误信封应传播 VisionError");
    assert!(!dest.exists(), "失败路径不应落地文件");
    ps.assert_async().await;
}

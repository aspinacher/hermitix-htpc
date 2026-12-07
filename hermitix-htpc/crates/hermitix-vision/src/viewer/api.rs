// vision viewer api (rule-22 split)
#[allow(unused_imports)]
use super::types::*;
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
use sqlx::SqlitePool;
#[allow(unused_imports)]
use std::path::Path;
#[allow(unused_imports)]
use std::sync::Arc;

/// VIS-11：photo 聚合详情（盘点 photo/{id} 行；读隔离 viewer+，403 经 client 归一）。
pub async fn fetch_detail(client: &VisionClient, id: &str) -> Result<PhotoDetailDto, VisionError> {
    client
        .get(&format!("/api/vision/photo/{id}"), Queue::Interactive)
        .await
}

/// VIS-11：缩略图/原图 presign（full=false 缩略图、true 原图；TTL 900s；
/// **禁按 jpeg 二进制解析**（T-VIS-01）——字节拉取见 submit_byte_download/stream_original）。
pub async fn fetch_thumb_presign(
    client: &VisionClient,
    id: &str,
    full: bool,
) -> Result<ThumbPresignDto, VisionError> {
    let path = format!("/api/vision/photo/{id}/thumb");
    if full {
        client
            .get_query(&path, &[("full", "true")], Queue::Interactive)
            .await
    } else {
        client.get(&path, Queue::Interactive).await
    }
}

/// presign URL → DownloadEngine 任务提交（B1：缩略图/原图批量字节全域唯一下载实现；
/// 先取 presign（full=true 原图）再 submit；调用方持引擎 Arc 轮询 status 观察进度）。
pub async fn submit_byte_download(
    client: &VisionClient,
    engine: &Arc<DownloadEngine>,
    photo_id: &str,
    dest: &Path,
    full: bool,
    sha256_expect: Option<String>,
) -> Result<DownloadId, VisionError> {
    let presign = fetch_thumb_presign(client, photo_id, full).await?;
    let mut task = DownloadTask::new(
        presign.url,
        dest.to_path_buf(),
        DownloadPriority::Interactive,
    );
    task.sha256_expect = sha256_expect;
    Ok(engine.submit(task).await)
}

/// VISION-05 单张原图流式读取（盘点 original 行：raw octet-stream 绕过信封；
/// client.stream_get 逐 chunk 回调）。缓冲累积后返回（chunk 回调为同步 FnMut，
/// 闭包内禁 await——边收边写的 File 句柄方案归调用方按需自建）。
pub async fn stream_original<F>(
    client: &VisionClient,
    photo_id: &str,
    mut on_progress: F,
) -> Result<Vec<u8>, VisionError>
where
    F: FnMut(u64, u64),
{
    let mut buf: Vec<u8> = Vec::new();
    client
        .stream_get(
            &format!("/api/vision/photo/{photo_id}/original"),
            |done, total, chunk| {
                buf.extend_from_slice(chunk);
                on_progress(done, total);
                Ok(())
            },
        )
        .await?;
    Ok(buf)
}

/// 流式落盘参考实现（stream_original + tokio::fs 整写 dest；返回字节数）。
pub async fn stream_original_to_file<F>(
    client: &VisionClient,
    photo_id: &str,
    dest: &Path,
    on_progress: F,
) -> Result<u64, VisionError>
where
    F: FnMut(u64, u64),
{
    let bytes = stream_original(client, photo_id, on_progress).await?;
    tokio::fs::write(dest, &bytes)
        .await
        .map_err(|e| VisionError::Internal(format!("原图落盘失败: {e}")))?;
    Ok(bytes.len() as u64)
}

/// VIS-21：新建批注（body ≤60000 + region 0..1 本地预检 → POST →
/// 回包 Annotation 实体 upsert 落本地缓存；不回滚语义同族）。
pub async fn create_annotation(
    client: &VisionClient,
    pool: &SqlitePool,
    photo_id: &str,
    body: &AnnotationCreateBody,
) -> Result<AnnotationDto, VisionError> {
    body.validate()?;
    let dto: AnnotationDto = client
        .post_json(
            &format!("/api/vision/photo/{photo_id}/annotations"),
            body,
            Queue::Interactive,
        )
        .await?;
    cache_annotation(pool, &dto).await?;
    Ok(dto)
}

/// VIS-21/16：批注清单（服务端 GET；回 {items:[]}）。
pub async fn list_annotations(
    client: &VisionClient,
    photo_id: &str,
) -> Result<Vec<AnnotationDto>, VisionError> {
    let page: AnnotationsPageDto = client
        .get(
            &format!("/api/vision/photo/{photo_id}/annotations"),
            Queue::Interactive,
        )
        .await?;
    Ok(page.items)
}

/// VIS-21：改批注 body（PUT；**仅 body 可改**；服务端先写 → 本地 update 幂等）。
pub async fn update_annotation(
    client: &VisionClient,
    pool: &SqlitePool,
    id: &str,
    body: &AnnotationUpdateBody,
) -> Result<AnnotationDto, VisionError> {
    let dto: AnnotationDto = client
        .put_json(
            &format!("/api/vision/annotation/{id}"),
            body,
            Queue::Interactive,
        )
        .await?;
    cache_annotation(pool, &dto).await?;
    Ok(dto)
}

/// VIS-21：删批注（DELETE；盘点：204 无体=正常成功态 → Ok(None)；
/// 本地同调用软删收敛，幂等 0 行不报错）。
pub async fn delete_annotation(
    client: &VisionClient,
    pool: &SqlitePool,
    id: &str,
) -> Result<(), VisionError> {
    let _: Option<serde_json::Value> = client
        .delete_req(&format!("/api/vision/annotation/{id}"), Queue::Interactive)
        .await?;
    db::annotations::soft_delete_annotation(pool, id)
        .await
        .map_err(db_err)?;
    Ok(())
}

/// VIS-21/22：本地批注缓存清单（断网可读；payload 解析为行视图）。
pub async fn local_annotations(
    pool: &SqlitePool,
    photo_id: &str,
) -> Result<Vec<LocalAnnotation>, VisionError> {
    let rows = db::annotations::list_by_photo(pool, photo_id)
        .await
        .map_err(db_err)?;
    Ok(rows.iter().map(LocalAnnotation::from_row).collect())
}

/// Annotation 实体 → 本地缓存行（kind="text"；payload={body,region 四字段}）。
/// insert 幂等：本地已有同 id 行时转 update（db insert 主键冲突会报错，故先查）。
async fn cache_annotation(pool: &SqlitePool, dto: &AnnotationDto) -> Result<(), VisionError> {
    let payload = serde_json::json!({
        "body": dto.body,
        "regionX": dto.region_x,
        "regionY": dto.region_y,
        "regionW": dto.region_w,
        "regionH": dto.region_h,
    })
    .to_string();
    if db::annotations::get_annotation(pool, &dto.id)
        .await
        .map_err(db_err)?
        .is_some()
    {
        db::annotations::update_annotation(pool, &dto.id, "text", &payload)
            .await
            .map_err(db_err)?;
    } else {
        db::annotations::insert_annotation(pool, &dto.id, &dto.photo_id, "text", &payload)
            .await
            .map_err(db_err)?;
    }
    Ok(())
}

/// VIS-16 解说兜底（T-VIS-05：captions 端点服务端缺失，04 §1.5 已显式接受兜底）：
/// 详情 DTO 的 annotations body 全文（photo 详情回包无 description 字段，实证）；
/// 空 body（纯空白）跳过。
pub fn captions_from_detail(detail: &PhotoDetailDto) -> Vec<String> {
    detail
        .annotations
        .iter()
        .filter_map(|a| a.body.clone().filter(|b| !b.trim().is_empty()))
        .collect()
}

/// payload → 批注正文（本地缓存 captions 兜底；非法 JSON/缺字段/空白 → None）。
pub fn body_from_payload(payload: &str) -> Option<String> {
    let v: serde_json::Value = serde_json::from_str(payload).ok()?;
    v.get("body")?
        .as_str()
        .map(str::to_string)
        .filter(|b| !b.trim().is_empty())
}

/// 本地解说兜底读（断网放映/查看器消费；annotations 升序拼接）。
pub async fn local_captions(pool: &SqlitePool, photo_id: &str) -> Result<Vec<String>, VisionError> {
    let rows = db::annotations::list_by_photo(pool, photo_id)
        .await
        .map_err(db_err)?;
    Ok(rows
        .iter()
        .filter_map(|r| body_from_payload(&r.payload))
        .collect())
}

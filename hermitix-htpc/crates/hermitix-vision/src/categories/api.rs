// vision categories api fns (rule-22 split)
#[allow(unused_imports)]
use super::dto::*;
#[allow(unused_imports)]
use super::dto::*;
#[allow(unused_imports)]
use super::mapping::*;
#[allow(unused_imports)]
use crate::client::{VisionClient, VisionError};
#[allow(unused_imports)]
use crate::db;
#[allow(unused_imports)]
use hermitix_net::Queue;
#[allow(unused_imports)]
use serde::{Deserialize, Serialize};
#[allow(unused_imports)]
use sqlx::SqlitePool;
#[allow(unused_imports)]
use std::collections::HashSet;
#[allow(unused_imports)]
use std::future::Future;

/// categories GET：全量分类清单（服务端 user_id 过滤，客户端不二次过滤）。
pub async fn fetch_categories(client: &VisionClient) -> Result<Vec<CategoryDto>, VisionError> {
    client
        .get("/api/vision/categories", Queue::Interactive)
        .await
}

/// categories POST：新建分类（Category 实体回 200；name 必填本地拦截，color 可省）。
/// 本地同调用 upsert 回包实体（不回滚语义）。
pub async fn create_category(
    client: &VisionClient,
    pool: &SqlitePool,
    name: &str,
    color: Option<&str>,
) -> Result<CategoryDto, VisionError> {
    let body = CategoryCreateBody {
        name: name.to_string(),
        color: color.map(str::to_string),
    };
    body.validate()?;
    let dto: CategoryDto = client
        .post_json("/api/vision/categories", &body, Queue::Interactive)
        .await?;
    cache_category(pool, &dto).await?;
    Ok(dto)
}

/// categories PUT：部分更新 name/color（回 Category 实体；创建者所有权 403→Forbidden）。
pub async fn update_category(
    client: &VisionClient,
    pool: &SqlitePool,
    id: &str,
    name: Option<&str>,
    color: Option<&str>,
) -> Result<CategoryDto, VisionError> {
    let body = CategoryUpdateBody {
        name: name.map(str::to_string),
        color: color.map(str::to_string),
    };
    body.validate()?;
    let dto: CategoryDto = client
        .put_json(
            &format!("/api/vision/categories/{id}"),
            &body,
            Queue::Interactive,
        )
        .await?;
    cache_category(pool, &dto).await?;
    Ok(dto)
}

/// categories DELETE：**204 无体**（逻辑删：解绑 photo_links+删行，不动物体）。
/// `delete_req::<Value> -> Ok(None)`=204 契约内正常成功态（Some 非空体同样收敛为成功）。
/// 本地同调用收敛：同一事务内先 unlink_all_by_category（解绑联结）后 delete_category
/// （幂等硬删，0 行=本地已不存在不报错）——镜像服务端收敛顺序（db-02 §3.3）。
pub async fn delete_category(
    client: &VisionClient,
    pool: &SqlitePool,
    id: &str,
) -> Result<(), VisionError> {
    let _: Option<serde_json::Value> = client
        .delete_req(&format!("/api/vision/categories/{id}"), Queue::Interactive)
        .await?;
    delete_category_local(pool, id).await
}

/// 分类删侧本地收敛（幂等：先清联结再删行，同事务保原子；0 行不报错）。
pub async fn delete_category_local(pool: &SqlitePool, id: &str) -> Result<(), VisionError> {
    let mut tx = pool.begin().await.map_err(db_err)?;
    db::categories::unlink_all_by_category(&mut *tx, id)
        .await
        .map_err(db_err)?;
    db::categories::delete_category(&mut *tx, id)
        .await
        .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    Ok(())
}

/// categories/{id}/photos POST：批量幂等打标（回 `{categoryId,added,alreadyMarked,unknown[]}`；
/// 未知 photoId 计入 unknown 不中断——客户端如实呈现）。
/// 本地同调用投影：**照抄服务端口径**——unknown 集合内的 id 不 link（服务端未标记，
/// 本地镜像不超前），其余 id 走 link_category（INSERT OR IGNORE 幂等，无 FK 约束）。
pub async fn mark_category_photos(
    client: &VisionClient,
    pool: &SqlitePool,
    category_id: &str,
    photo_ids: &[String],
) -> Result<CategoryMarkResultDto, VisionError> {
    let body = PhotoIdsBody {
        photo_ids: photo_ids.to_vec(),
    };
    let dto: CategoryMarkResultDto = client
        .post_json(
            &format!("/api/vision/categories/{category_id}/photos"),
            &body,
            Queue::Interactive,
        )
        .await?;
    project_category_marks(pool, category_id, photo_ids, &dto.unknown).await?;
    Ok(dto)
}

/// categories/{id}/photos POST 请求体（契约 body 口径 `{photoIds:[...]}`）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PhotoIdsBody {
    #[serde(alias = "photo_ids")]
    pub photo_ids: Vec<String>,
}

/// 批量打标本地投影：unknown 跳过、其余幂等 link（返回本地新联结行数）。
pub async fn project_category_marks(
    pool: &SqlitePool,
    category_id: &str,
    photo_ids: &[String],
    unknown: &[String],
) -> Result<u64, VisionError> {
    let skip: HashSet<&str> = unknown.iter().map(String::as_str).collect();
    let mut linked = 0u64;
    for id in photo_ids {
        if skip.contains(id.as_str()) {
            continue; // 服务端未标记（unknown），本地镜像不超前
        }
        linked += db::categories::link_category(pool, id, category_id)
            .await
            .map_err(db_err)?;
    }
    Ok(linked)
}

/// categories/{id}/photos/{photoId} DELETE：**204 无体**（解单条分类链接）。
/// 本地同调用收敛：unlink_category（幂等，0 行=本地已无联结不报错）。
pub async fn unmark_category_photo(
    client: &VisionClient,
    pool: &SqlitePool,
    category_id: &str,
    photo_id: &str,
) -> Result<(), VisionError> {
    let _: Option<serde_json::Value> = client
        .delete_req(
            &format!("/api/vision/categories/{category_id}/photos/{photo_id}"),
            Queue::Interactive,
        )
        .await?;
    db::categories::unlink_category(pool, photo_id, category_id)
        .await
        .map_err(db_err)?;
    Ok(())
}

/// gallery/{id}/categories GET：图库物理分类清单。
/// 注意 photo_count 语义差异：本清单 photo_count=**物理目录前缀计数（物理真相口径）**，
/// 与逻辑 `GET /api/vision/categories` 的 photoCount（链接表子查询）不同源——UI 同屏
/// 展示两族时须分区标注，禁混同为同一数字。
pub async fn fetch_gallery_categories(
    client: &VisionClient,
    gallery_id: &str,
) -> Result<Vec<CategoryDto>, VisionError> {
    client
        .get(
            &format!("/api/vision/gallery/{gallery_id}/categories"),
            Queue::Interactive,
        )
        .await
}

/// gallery/{id}/categories POST：物理建分类（Category 实体回 200；物理建子目录+.keep 哨兵；
/// name 本地预检（非空+禁路径分隔符/..）；同名 409→VisionError::Conflict 刷新重试）。
/// 本地同调用 upsert 回包实体（不回滚语义）。
pub async fn create_gallery_category(
    client: &VisionClient,
    pool: &SqlitePool,
    gallery_id: &str,
    name: &str,
) -> Result<CategoryDto, VisionError> {
    let body = GalleryCategoryNameBody {
        name: name.to_string(),
    };
    body.validate()?;
    let dto: CategoryDto = client
        .post_json(
            &format!("/api/vision/gallery/{gallery_id}/categories"),
            &body,
            Queue::Interactive,
        )
        .await?;
    cache_category(pool, &dto).await?;
    Ok(dto)
}

/// category/{id} 物理 PUT：改名（回 Category 实体）。
/// 改名=服务端物理目录迁移+object_key/thumb_key 回写+旧哨兵清理——**client 只发请求，
/// 禁本地推演迁移结果**（本地仅按回包实体投影缓存）；存储降级 502→VisionError::External。
pub async fn rename_physical_category(
    client: &VisionClient,
    pool: &SqlitePool,
    id: &str,
    name: &str,
) -> Result<CategoryDto, VisionError> {
    let body = CategoryRenameBody {
        name: name.to_string(),
    };
    body.validate()?;
    let dto: CategoryDto = client
        .put_json(
            &format!("/api/vision/category/{id}"),
            &body,
            Queue::Interactive,
        )
        .await?;
    cache_category(pool, &dto).await?;
    Ok(dto)
}

/// category/{id} 物理 DELETE：回 `{deleted:cid}`（物理删：目录非空 remaining>0 服务端
/// 422 拒绝→如实呈现，**禁客户端预清空**）。
/// 本地同调用收敛：同事务先 unlink_all_by_category 后 delete_category（幂等，0 行不报错）。
pub async fn delete_physical_category(
    client: &VisionClient,
    pool: &SqlitePool,
    id: &str,
) -> Result<DeletedRefDto, VisionError> {
    let dto: DeletedRefDto = client
        .delete_req(&format!("/api/vision/category/{id}"), Queue::Interactive)
        .await?
        .expect("物理 category DELETE 有体回包（Ok(None)=契约漂移，按 unwrap 兜底）");
    delete_category_local(pool, id).await?;
    Ok(dto)
}

/// photo/{photoId}/move POST：照片移类（回 **Photo 实体**非 {ok}）。
/// categoryId/categoryName 皆空=移回图库根（合法语义）；两者互斥目标由服务端裁决
/// （同时传时服务端口径优先，客户端不猜）。
/// 本地同调用投影：按回包实体整行收敛 object_key/thumb_key/categories_csv 三列
/// （不回滚语义：本地无该照片行时跳过）——**photo_categories 联结表层不在本函数内改**：
/// 本地无 unlink_all_by_photo 原语（db 冻结构），链接替换由下次服务端整批投影收敛。
pub async fn move_photo(
    client: &VisionClient,
    pool: &SqlitePool,
    photo_id: &str,
    category_id: Option<&str>,
    category_name: Option<&str>,
) -> Result<PhotoDto, VisionError> {
    let body = MoveBody {
        category_id: category_id.map(str::to_string),
        category_name: category_name.map(str::to_string),
    };
    body.validate()?;
    let dto: PhotoDto = client
        .post_json(
            &format!("/api/vision/photo/{photo_id}/move"),
            &body,
            Queue::Interactive,
        )
        .await?;
    project_moved_photo(pool, &dto).await?;
    Ok(dto)
}

/// move 回包 Photo 实体 → 本地行收敛（object_key/thumb_key/categories_csv 按回包直写；
/// 本地无行跳过；其余列不动=不回滚语义）。
pub async fn project_moved_photo(pool: &SqlitePool, dto: &PhotoDto) -> Result<(), VisionError> {
    if let Some(mut row) = db::photos::get_photo(pool, &dto.id).await.map_err(db_err)? {
        row.object_key = dto.object_key.clone();
        row.thumb_key = dto.thumb_key.clone();
        row.categories_csv = dto.categories_csv.clone();
        db::photos::upsert_photos(pool, std::slice::from_ref(&row))
            .await
            .map_err(db_err)?;
    }
    Ok(())
}

/// gallery/{id}/tags GET：图库标签清单（List<Tag> 全量，viewer+）。
pub async fn fetch_gallery_tags(
    client: &VisionClient,
    gallery_id: &str,
) -> Result<Vec<TagDto>, VisionError> {
    client
        .get(
            &format!("/api/vision/gallery/{gallery_id}/tags"),
            Queue::Interactive,
        )
        .await
}

/// gallery/{id}/tags POST：建标签（Tag 实体回 200；同名幂等返回既有 findByName 命中即回；
/// name ≤64、禁 csv 分隔符本地预检；空名/超长/分隔符服务端 400/422）。
/// 本地同调用 upsert 回包实体（不回滚语义）。
pub async fn create_gallery_tag(
    client: &VisionClient,
    pool: &SqlitePool,
    gallery_id: &str,
    name: &str,
) -> Result<TagDto, VisionError> {
    let body = TagCreateBody {
        name: name.to_string(),
    };
    body.validate()?;
    let dto: TagDto = client
        .post_json(
            &format!("/api/vision/gallery/{gallery_id}/tags"),
            &body,
            Queue::Interactive,
        )
        .await?;
    cache_tag(pool, &dto).await?;
    Ok(dto)
}

/// tag/{tagId} DELETE：删标签（回 `{deleted:tagId}`；级联解绑 photo_tag）。
/// 本地同调用收敛：同事务先 unlink_all_by_tag 后 delete_tag（幂等，0 行不报错）。
pub async fn delete_tag(
    client: &VisionClient,
    pool: &SqlitePool,
    tag_id: &str,
) -> Result<DeletedRefDto, VisionError> {
    let dto: DeletedRefDto = client
        .delete_req(&format!("/api/vision/tag/{tag_id}"), Queue::Interactive)
        .await?
        .expect("tag DELETE 有体回包（Ok(None)=契约漂移，按 unwrap 兜底）");
    delete_tag_local(pool, tag_id).await?;
    Ok(dto)
}

/// 标签删侧本地收敛（幂等：先清联结再删行，同事务保原子；0 行不报错）。
pub async fn delete_tag_local(pool: &SqlitePool, tag_id: &str) -> Result<(), VisionError> {
    let mut tx = pool.begin().await.map_err(db_err)?;
    db::tags::unlink_all_by_tag(&mut *tx, tag_id)
        .await
        .map_err(db_err)?;
    db::tags::delete_tag(&mut *tx, tag_id)
        .await
        .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    Ok(())
}

/// photo/{photoId}/tags GET：照片维度标签清单（List<Tag>，viewer+）。
pub async fn fetch_photo_tags(
    client: &VisionClient,
    photo_id: &str,
) -> Result<Vec<TagDto>, VisionError> {
    client
        .get(
            &format!("/api/vision/photo/{photo_id}/tags"),
            Queue::Interactive,
        )
        .await
}

/// photo/{photoId}/tags POST：按名 upsert+link（回 **List<Tag>**=该照片全部标签；
/// 空 names 服务端 400——本地先行拦截）。
/// 本地同调用收敛：回包全量 tags upsert 落缓存 + 逐条 link（幂等）——本地投影与服务端
/// 回包收敛到同一全集（不猜增量）。
pub async fn add_photo_tags(
    client: &VisionClient,
    pool: &SqlitePool,
    photo_id: &str,
    names: &[String],
) -> Result<Vec<TagDto>, VisionError> {
    let body = PhotoTagNamesBody {
        names: names.to_vec(),
    };
    body.validate()?;
    let dtos: Vec<TagDto> = client
        .post_json(
            &format!("/api/vision/photo/{photo_id}/tags"),
            &body,
            Queue::Interactive,
        )
        .await?;
    project_photo_tags(pool, photo_id, &dtos).await?;
    Ok(dtos)
}

/// photo/{photoId}/tag/{tagId} DELETE：解绑（回 **List<Tag>**=解绑后剩余标签，**非 204**）。
/// 本地同调用收敛：unlink_tag（幂等）+ 回包剩余 tags upsert 落缓存（不猜存量）。
pub async fn remove_photo_tag(
    client: &VisionClient,
    pool: &SqlitePool,
    photo_id: &str,
    tag_id: &str,
) -> Result<Vec<TagDto>, VisionError> {
    let dtos: Vec<TagDto> = client
        .delete_req(
            &format!("/api/vision/photo/{photo_id}/tag/{tag_id}"),
            Queue::Interactive,
        )
        .await?
        .expect("photo/tag 解绑回 List<Tag> 有体（Ok(None)=契约漂移，按 unwrap 兜底）");
    db::tags::unlink_tag(pool, photo_id, tag_id)
        .await
        .map_err(db_err)?;
    project_photo_tags(pool, photo_id, &dtos).await?;
    Ok(dtos)
}

/// 照片标签本地投影：tags upsert 落缓存 + 逐条 link photo（幂等 INSERT OR IGNORE）。
pub async fn project_photo_tags(
    pool: &SqlitePool,
    photo_id: &str,
    tags: &[TagDto],
) -> Result<(), VisionError> {
    let rows: Vec<db::tags::TagRow> = tags.iter().map(tag_to_row).collect();
    db::tags::upsert_tags(pool, &rows).await.map_err(db_err)?;
    for tag in tags {
        db::tags::link_tag(pool, photo_id, &tag.id)
            .await
            .map_err(db_err)?;
    }
    Ok(())
}

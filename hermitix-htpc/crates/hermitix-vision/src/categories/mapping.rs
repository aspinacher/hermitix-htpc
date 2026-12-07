// vision categories mapping (rule-22 split)
#[allow(unused_imports)]
use super::api::*;
#[allow(unused_imports)]
use super::dto::*;
#[allow(unused_imports)]
use crate::client::{VisionClient, VisionError};
#[allow(unused_imports)]
use crate::db;
#[allow(unused_imports)]
use sqlx::SqlitePool;

/// CategoryDto → 缓存行（db categories 仓储四列）。
pub fn category_to_row(dto: &CategoryDto) -> db::categories::CategoryRow {
    db::categories::CategoryRow {
        id: dto.id.clone(),
        name: dto.name.clone(),
        color: dto.color.clone(),
        sort: dto.sort.unwrap_or(0),
    }
}

/// 单分类投影落缓存（create/update/rename 回包同调用 upsert；幂等）。
pub async fn cache_category(pool: &SqlitePool, dto: &CategoryDto) -> Result<(), VisionError> {
    db::categories::upsert_categories(pool, &[category_to_row(dto)])
        .await
        .map_err(db_err)?;
    Ok(())
}

/// 分类整批投影（幂等 upsert；返回缓存行数）。
pub async fn cache_categories(
    pool: &SqlitePool,
    dtos: &[CategoryDto],
) -> Result<usize, VisionError> {
    let rows: Vec<db::categories::CategoryRow> = dtos.iter().map(category_to_row).collect();
    let n = db::categories::upsert_categories(pool, &rows)
        .await
        .map_err(db_err)?;
    Ok(n as usize)
}

/// 分类读侧同步：服务端拉全量 → 落缓存镜像（返回缓存行数）。
pub async fn sync_categories(
    client: &VisionClient,
    pool: &SqlitePool,
) -> Result<usize, VisionError> {
    let dtos = fetch_categories(client).await?;
    cache_categories(pool, &dtos).await
}

/// 本地分类清单（首帧快照读；缓存投影，服务端为真相）。
pub async fn local_categories(
    pool: &SqlitePool,
) -> Result<Vec<db::categories::CategoryRow>, VisionError> {
    db::categories::list_categories(pool).await.map_err(db_err)
}

/// 本地照片分类（photo_categories 联结表真过滤；categories_csv 禁作过滤键，03 §4.2 实证）。
pub async fn local_categories_by_photo(
    pool: &SqlitePool,
    photo_id: &str,
) -> Result<Vec<db::categories::CategoryRow>, VisionError> {
    db::categories::list_categories_by_photo(pool, photo_id)
        .await
        .map_err(db_err)
}

/// TagDto → 缓存行（db tags 仓储两列）。
pub fn tag_to_row(dto: &TagDto) -> db::tags::TagRow {
    db::tags::TagRow {
        id: dto.id.clone(),
        name: dto.name.clone(),
    }
}

/// 标签整批投影（幂等 upsert；返回缓存行数）。
pub async fn cache_tags(pool: &SqlitePool, dtos: &[TagDto]) -> Result<usize, VisionError> {
    let rows: Vec<db::tags::TagRow> = dtos.iter().map(tag_to_row).collect();
    let n = db::tags::upsert_tags(pool, &rows).await.map_err(db_err)?;
    Ok(n as usize)
}

/// 单标签投影落缓存（create_gallery_tag 回包同调用 upsert；幂等）。
pub async fn cache_tag(pool: &SqlitePool, dto: &TagDto) -> Result<(), VisionError> {
    db::tags::upsert_tags(pool, &[tag_to_row(dto)])
        .await
        .map_err(db_err)?;
    Ok(())
}

/// 本地标签清单（缓存投影读）。
pub async fn local_tags(pool: &SqlitePool) -> Result<Vec<db::tags::TagRow>, VisionError> {
    db::tags::list_tags(pool).await.map_err(db_err)
}

/// 本地照片标签（photo_tags 联结表真过滤；tags_csv 禁作过滤键，03 §4.2 实证）。
pub async fn local_tags_by_photo(
    pool: &SqlitePool,
    photo_id: &str,
) -> Result<Vec<db::tags::TagRow>, VisionError> {
    db::tags::list_tags_by_photo(pool, photo_id)
        .await
        .map_err(db_err)
}

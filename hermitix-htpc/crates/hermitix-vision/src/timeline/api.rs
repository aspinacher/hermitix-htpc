// vision timeline api (rule-22 split)
#[allow(unused_imports)]
use super::month::*;
#[allow(unused_imports)]
use super::types::*;
#[allow(unused_imports)]
use crate::client::{VisionClient, VisionError};
#[allow(unused_imports)]
use crate::db;
#[allow(unused_imports)]
use hermitix_net::Queue;
#[allow(unused_imports)]
use serde::Deserialize;
#[allow(unused_imports)]
use sqlx::SqlitePool;

/// VIS-01/VIS-02：photos GET 单页（limit clamp 1..500 默认 60；offset 默认 0；
/// 筛选参数原样拼接 query——client 层不识分页/筛选语义，T-VIS-03）。
pub async fn fetch_page(
    client: &VisionClient,
    filter: &TimelineFilter<'_>,
    limit: i64,
    offset: i64,
) -> Result<PhotosPageDto, VisionError> {
    let mut params: Vec<(String, String)> = vec![
        ("limit".to_string(), clamp_limit(limit).to_string()),
        ("offset".to_string(), clamp_offset(offset).to_string()),
    ];
    params.extend(filter.pairs());
    let refs: Vec<(&str, &str)> = params
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    client
        .get_query("/api/vision/photos", &refs, Queue::Interactive)
        .await
}

/// dates GET（盘点：DISTINCT DATE(taken_at) 倒序全量；有筛选时同 Filters 口径）。
pub async fn fetch_dates(
    client: &VisionClient,
    filter: &TimelineFilter<'_>,
) -> Result<Vec<String>, VisionError> {
    let pairs = filter.pairs();
    let refs: Vec<(&str, &str)> = pairs
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    client
        .get_query("/api/vision/dates", &refs, Queue::Interactive)
        .await
}

/// 服务端单页 → 本地缓存投影（upsert_photos 整体 upsert；本地列不回滚）。
/// 逐 DTO 读既有行保本地列（同 media `cache_items` 口径）；返回 upsert 行数。
pub async fn project_page(pool: &SqlitePool, page: &PhotosPageDto) -> Result<u64, VisionError> {
    let mut rows: Vec<db::photos::PhotoRow> = Vec::with_capacity(page.items.len());
    for dto in &page.items {
        let existing = db::photos::get_photo(pool, &dto.id).await.map_err(db_err)?;
        rows.push(dto.to_row(existing.as_ref()));
    }
    db::photos::upsert_photos(pool, &rows).await.map_err(db_err)
}

/// refresh 全流程（14:26 裁决缓存镜像口径）：服务端单页拉取 → 整体投影落缓存。
pub async fn refresh_timeline(
    client: &VisionClient,
    pool: &SqlitePool,
    filter: &TimelineFilter<'_>,
    limit: i64,
    offset: i64,
) -> Result<usize, VisionError> {
    let page = fetch_page(client, filter, limit, offset).await?;
    let n = project_page(pool, &page).await?;
    Ok(n as usize)
}

/// 本地时间线分页（db photos 仓储承接：favorite 置顶 DESC + taken_at DESC，排 deleted；
/// limit/offset 同样过契约收敛）。
pub async fn local_page(
    pool: &SqlitePool,
    limit: i64,
    offset: i64,
) -> Result<Vec<db::photos::PhotoBrief>, VisionError> {
    db::photos::list_timeline(pool, clamp_limit(limit), clamp_offset(offset))
        .await
        .map_err(db_err)
}

/// 读侧优先编排（本地缓存先行，冷缓存 miss 才回源一次）：
/// - 本地该页非空 → 直接返回（不发请求）；
/// - 本地整表冷（无拍摄日期锚）→ 服务端拉单页投影后重读本地；
/// - 缓存热但该页为空 = 已翻到末页之后，**不回源**（服务端必然同空，T-VIS-03 空批终止）。
pub async fn timeline_page(
    client: &VisionClient,
    pool: &SqlitePool,
    filter: &TimelineFilter<'_>,
    limit: i64,
    offset: i64,
) -> Result<Vec<db::photos::PhotoBrief>, VisionError> {
    let local = local_page(pool, limit, offset).await?;
    if !local.is_empty() {
        return Ok(local);
    }
    let warm = !db::photos::list_taken_dates(pool)
        .await
        .map_err(db_err)?
        .is_empty();
    if warm {
        return Ok(local);
    }
    refresh_timeline(client, pool, filter, limit, offset).await?;
    local_page(pool, limit, offset).await
}

/// 本地拍摄日期清单（DISTINCT 日粒度降序；分组吸附锚 + 缓存热否判据）。
pub async fn local_taken_dates(pool: &SqlitePool) -> Result<Vec<String>, VisionError> {
    db::photos::list_taken_dates(pool).await.map_err(db_err)
}

/// favorite 本地置顶切换（服务端无 favorite 实证、不同步；本地列即「骗 UI 态」呈现，
/// db::photos::set_favorite 薄封装）。不存在 id 返 0 行。
pub async fn set_favorite_local(
    pool: &SqlitePool,
    id: &str,
    favorite: bool,
) -> Result<u64, VisionError> {
    db::photos::set_favorite(pool, id, favorite)
        .await
        .map_err(db_err)
}

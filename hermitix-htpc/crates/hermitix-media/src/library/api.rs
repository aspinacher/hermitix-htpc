// media library api (rule-22 split)
#[allow(unused_imports)]
use super::common::{db_err, DEFAULT_PAGE_SIZE, MAX_CATEGORY_DEPTH, MAX_FETCH_PAGES};
#[allow(unused_imports)]
use super::dto::*;
#[allow(unused_imports)]
use super::tree::*;
#[allow(unused_imports)]
use crate::client::{MediaClient, MediaError};
#[allow(unused_imports)]
use crate::db;
#[allow(unused_imports)]
use hermitix_net::Queue;
#[allow(unused_imports)]
use sqlx::SqlitePool;
#[allow(unused_imports)]
use std::collections::HashSet;

/// 单页拉取（MEDIA-19：page+size；page/size 由调用方给，服务端另有非数字静默回落）。
pub async fn fetch_page(
    client: &MediaClient,
    page: i64,
    size: i64,
    filter: &MediaListFilter<'_>,
) -> Result<MediaListDto, MediaError> {
    let mut params: Vec<(String, String)> = vec![
        ("page".to_string(), page.max(1).to_string()),
        ("size".to_string(), size.max(1).to_string()),
    ];
    params.extend(filter.pairs());
    let refs: Vec<(&str, &str)> = params
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    client
        .get_query("/api/media", &refs, Queue::Background)
        .await
}

/// 分页拉全量（page+size 循环直到收齐 total 或空页；页数防呆 MAX_FETCH_PAGES）。
/// 旧仓踩坑（453 行旧稿 :293 注释）：固定 page=1&size=50 会静默截断大库，故循环收齐。
pub async fn fetch_all(
    client: &MediaClient,
    filter: &MediaListFilter<'_>,
) -> Result<Vec<MediaItemDto>, MediaError> {
    let mut all: Vec<MediaItemDto> = Vec::new();
    let mut page: i64 = 1;
    loop {
        let dto = fetch_page(client, page, DEFAULT_PAGE_SIZE, filter).await?;
        let fetched = dto.items.len() as i64;
        all.extend(dto.items);
        // 收齐条件：空页 / 短页（末页）/ 已达 total；否则防呆上限后翻页。
        if fetched == 0
            || fetched < DEFAULT_PAGE_SIZE
            || (dto.total > 0 && all.len() as i64 >= dto.total)
        {
            break;
        }
        if page as u32 >= MAX_FETCH_PAGES {
            break;
        }
        page += 1;
    }
    Ok(all)
}

/// items 投影落缓存（本地不回滚：watched/last_position/deleted 按既有行保留）。
pub async fn cache_items(pool: &SqlitePool, dtos: &[MediaItemDto]) -> Result<u64, MediaError> {
    let mut rows: Vec<db::items::MediaItemRow> = Vec::with_capacity(dtos.len());
    for dto in dtos {
        let existing = db::items::get_item(pool, &dto.id).await.map_err(db_err)?;
        rows.push(dto.to_row(existing.as_ref()));
    }
    db::items::refresh_items(pool, &rows).await.map_err(db_err)
}

/// 读侧全量同步：服务端分页拉全量 → 落缓存镜像（返回缓存行数）。
pub async fn sync_library(
    client: &MediaClient,
    pool: &SqlitePool,
    filter: &MediaListFilter<'_>,
) -> Result<usize, MediaError> {
    let dtos = fetch_all(client, filter).await?;
    let n = cache_items(pool, &dtos).await?;
    Ok(n as usize)
}

/// 本地首帧快照（COM-12 rating<=r 只在查询层过滤；DTO 不过滤）。
pub async fn local_first_frame(
    pool: &SqlitePool,
    rating_max: Option<i64>,
    limit: i64,
) -> Result<Vec<db::items::MediaItemBrief>, MediaError> {
    db::items::list_first_frame(pool, rating_max, limit)
        .await
        .map_err(db_err)
}

/// MEDIA-16：媒体库整表（无分页）。
pub async fn fetch_libraries(client: &MediaClient) -> Result<Vec<LibraryDto>, MediaError> {
    client.get("/api/libraries", Queue::Interactive).await
}

/// MEDIA-18：触发单库同步扫描（同步扫完返回计数；prefix 可省）。
pub async fn scan_library(
    client: &MediaClient,
    library_id: &str,
    prefix: Option<&str>,
) -> Result<ScanResultDto, MediaError> {
    let body = ScanBody {
        prefix: prefix.map(str::to_string),
    };
    client
        .post_json(
            &format!("/api/libraries/{library_id}/scan"),
            &body,
            Queue::Background,
        )
        .await
}

/// MEDIA-30：分类列表（父分类 item_count 含全部子孙）。
pub async fn fetch_categories(client: &MediaClient) -> Result<Vec<CategoryDto>, MediaError> {
    client.get("/api/categories", Queue::Interactive).await
}

/// 分类 DTO → 缓存行（deleted 恒 false：服务端硬删，本地投影不置删除态）。
pub fn category_to_row(dto: &CategoryDto) -> db::categories::CategoryRow {
    db::categories::CategoryRow {
        id: dto.id.clone(),
        parent_id: dto.parent_id.clone(),
        name: dto.name.clone(),
        icon: dto.icon.clone(),
        sort: dto.sort.unwrap_or(0),
        deleted: false,
    }
}

/// 分类投影落缓存（幂等整批 upsert）。
pub async fn cache_categories(pool: &SqlitePool, dtos: &[CategoryDto]) -> Result<u64, MediaError> {
    let rows: Vec<db::categories::CategoryRow> = dtos.iter().map(category_to_row).collect();
    db::categories::refresh_categories(pool, &rows)
        .await
        .map_err(db_err)
}

/// 分类读侧同步：服务端拉取 → 落缓存（返回缓存行数）。
pub async fn sync_categories(client: &MediaClient, pool: &SqlitePool) -> Result<usize, MediaError> {
    let dtos = fetch_categories(client).await?;
    let n = cache_categories(pool, &dtos).await?;
    Ok(n as usize)
}

/// 本地分类树（list_categories 读 → flatten 扁平化，环保护）。
pub async fn local_category_tree(pool: &SqlitePool) -> Result<Vec<CategoryNode>, MediaError> {
    let rows = db::categories::list_categories(pool)
        .await
        .map_err(db_err)?;
    Ok(flatten_categories(&rows))
}

/// MEDIA-31：新建分类（201 回平铺 Category 实体）。
/// 空 name 客户端先行拦截 → post_json → 本地缓存同调用刷新（不回滚语义：服务端先写
/// 成功 → 回包实体 upsert 落缓存镜像，同 cache_items/sync_* 写侧家族口径）。
pub async fn create_category(
    client: &MediaClient,
    pool: &SqlitePool,
    name: &str,
    parent_id: Option<&str>,
) -> Result<CategoryDto, MediaError> {
    let body = CategoryCreateBody {
        name: name.to_string(),
        parent_id: parent_id.map(str::to_string),
    };
    body.validate()?;
    let dto: CategoryDto = client
        .post_json("/api/categories", &body, Queue::Interactive)
        .await?;
    refresh_category_cache(pool, &dto).await?;
    Ok(dto)
}

/// MEDIA-32：更新分类 name（回 200 更新后实体而非 {ok}）。
/// 空 name 客户端先行拦截；body 只载明 name（无 parent_id 移动）；本地同调用 upsert 回包实体。
pub async fn update_category(
    client: &MediaClient,
    pool: &SqlitePool,
    id: &str,
    name: &str,
) -> Result<CategoryDto, MediaError> {
    let body = CategoryUpdateBody {
        name: Some(name.to_string()),
    };
    body.validate()?;
    let dto: CategoryDto = client
        .put_json(&format!("/api/categories/{id}"), &body, Queue::Interactive)
        .await?;
    refresh_category_cache(pool, &dto).await?;
    Ok(dto)
}

/// MEDIA-33：删除分类（服务端先清 item 的 category_id 再删，204 空响应体）。
/// `delete_req -> Ok(None)` 双语义分流（M3-b 已与 media-client-worker 敲定）：
/// categories 的 None=204 **契约内正常成功态**；`media/{id}` 的 None 才是契约漂移
/// （判 Internal，见 detail.rs::delete_media）——本函数按 categories 口径把 None 收敛为成功。
/// 本地同调用硬删收敛（幂等，0 行=本地已不存在，不报错）；item 行 category_id 不清——
/// 服务端已清，下次整批投影收敛（不回滚语义同族）。
pub async fn delete_category(
    client: &MediaClient,
    pool: &SqlitePool,
    id: &str,
) -> Result<(), MediaError> {
    let _: Option<serde_json::Value> = client
        .delete_req(&format!("/api/categories/{id}"), Queue::Interactive)
        .await?;
    // None=204 正常成功态；Some(非空体)（如实采回 {ok}）同样收敛为成功：删除语义幂等。
    remove_category_local(pool, id).await
}

/// 分类写侧本地缓存同调用刷新（create/update 共用本地段）：
/// DTO → row（deleted 恒 false，服务端硬删投影口径）→ 幂等 upsert。
pub async fn refresh_category_cache(
    pool: &SqlitePool,
    dto: &CategoryDto,
) -> Result<(), MediaError> {
    let row = category_to_row(dto);
    db::categories::refresh_categories(pool, &[row])
        .await
        .map_err(db_err)?;
    Ok(())
}

/// 分类删侧本地收敛（幂等硬删，0 行=本地已不存在，不报错；db 层预置原语薄封装）。
pub async fn remove_category_local(pool: &SqlitePool, id: &str) -> Result<(), MediaError> {
    db::categories::delete_category(pool, id)
        .await
        .map_err(db_err)?;
    Ok(())
}

//! library（M3-b 读侧+分类写侧）：媒体库列表 / 分类树 / 扫描触发 / items 全量缓存 /
//! 分类新建·改名·删除（MEDIA-31/32/33，续派小批：读侧 owner 施工，db 硬删原语预置）。
//!
//! 契约锚点（04 §4.1 media 组 + 契约盘点实测口径；与 04 旧稿冲突以盘点为准）：
//! - MEDIA-16 `GET /api/libraries`：整表返回无分页；
//! - MEDIA-18 `POST /api/libraries/{id}/scan`：同步扫描扫完返回计数，body 可带 prefix；
//! - MEDIA-19 `GET /api/media`：**page+size**（size 默认 50、page 默认 1；
//!   非数字服务端静默回落不报 400），本模块分页循环收齐 total；
//! - MEDIA-30 `GET /api/categories`：父分类 item_count 已含全部子孙（subtreeCounts）。
//! - MEDIA-31 `POST /api/categories`：body name/parent_id；201 回平铺 Category 实体
//!   （Raw 信封由 net 按 path 自动判定）；空 name 服务端 400，客户端先行拦截；
//! - MEDIA-32 `PUT /api/categories/{id}`：body 只载明 name（**不提供 parent_id 移动**，
//!   未载明即不臆造）；name 空串→400；回 200 更新后实体而非 {ok}；
//! - MEDIA-33 `DELETE /api/categories/{id}`：服务端先清 item 的 category_id 再删分类；
//!   **204 空响应体=正常成功态**（delete_req Ok(None) 双语义分流见 detail.rs 注释）。
//!
//! 分页双轨硬事实（D-MEDIA-04）：/api/media=page+size，playback history=limit
//! （history 模块）；本模块禁把任何端点按 limit 解析。
//!
//! 本地口径（2026-11-26 14:26 裁决）：服务端 MySQL+S3=唯一真相，本地 SQLite=
//! 缓存镜像。投影语义：refresh_items 整体 upsert；watched/last_position 为本地
//! 反写冗余列（history 双写），整批投影时按既有行保留，防进度被清掉（不回滚语义）。

use std::collections::{HashMap, HashSet};

use hermitix_net::Queue;
use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;

use crate::client::{MediaClient, MediaError};
use crate::db;

/// MEDIA-19：size 契约默认 50（服务端非数字静默回落默认值，客户端同默认）。
pub const DEFAULT_PAGE_SIZE: i64 = 50;

/// 分页拉全量的页数防呆上限：200 页 × 50 条 = 10000 条（防服务端 count 异常空转）。
pub const MAX_FETCH_PAGES: u32 = 200;

/// 分类树扁平化最大深度（旧仓 pc-windows 口径提额）：超深链剪断，残节点由补扫兜底。
pub const MAX_CATEGORY_DEPTH: usize = 16;

/// sqlx 错误 → MediaError（DB 层失败归一 Internal，透传原文供排障）。
pub fn db_err(e: sqlx::Error) -> MediaError {
    MediaError::Internal(e.to_string())
}

/// 媒体条目 DTO（L2 MediaItem 平铺实体）。
///
/// 命名口径：L2 Jackson 默认 camelCase（`objectKey/titleRaw/fileSize…`，无命名
/// 策略配置，源码实证）；契约盘点「snake_case」列与 Map 信封 snake_case 并存
/// （sample 均 pending-live-capture，04 §2.1 双路识别精神），故逐字段 `alias`
/// 同收 snake_case，两种形态均可解析（订正旧仓 camelCase-only 拍平）。
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaItemDto {
    pub id: String,
    /// 刮削后标题（L2 服务端实体无此列；sync push/本地刮削回填时携带才解析）。
    #[serde(default)]
    pub title: Option<String>,
    /// 原始文件名标题（刮削前 fallback 展示）。
    #[serde(default, alias = "title_raw")]
    pub title_raw: Option<String>,
    #[serde(default, alias = "object_key")]
    pub object_key: Option<String>,
    #[serde(default, alias = "category_id")]
    pub category_id: Option<String>,
    #[serde(default, alias = "library_id")]
    pub library_id: Option<String>,
    #[serde(default, alias = "file_size")]
    pub file_size: Option<i64>,
    #[serde(default)]
    pub duration: Option<i64>,
    #[serde(default)]
    pub width: Option<i64>,
    #[serde(default)]
    pub height: Option<i64>,
    #[serde(default)]
    pub format: Option<String>,
    /// 封面 -> meta.thumbnails(domain='media',variant='t')（本地投影独有列）。
    #[serde(default, alias = "cover_thumb_id")]
    pub cover_thumb_id: Option<String>,
    /// COM-12 分级（1=普通/2=青少年/3=成人；查询层 rating<=r 过滤依据）。
    #[serde(default)]
    pub rating: Option<i64>,
}

impl MediaItemDto {
    /// 投影标题：刮削 title 优先，回落 titleRaw，再回落 id（media_items.title NOT NULL）。
    pub fn display_title(&self) -> String {
        self.title
            .clone()
            .or_else(|| self.title_raw.clone())
            .unwrap_or_else(|| self.id.clone())
    }

    /// DTO → 缓存行。watched/last_position 取既有行（本地反写列，整批投影不清零——
    /// 本地不回滚语义）；deleted 同样保留既有软删态；rating 服务端实体不返回→None。
    pub fn to_row(&self, existing: Option<&db::items::MediaItemRow>) -> db::items::MediaItemRow {
        db::items::MediaItemRow {
            id: self.id.clone(),
            title: self.display_title(),
            title_raw: self.title_raw.clone(),
            object_key: self.object_key.clone(),
            category_id: self.category_id.clone(),
            library_id: self.library_id.clone(),
            file_size: self.file_size,
            duration: self.duration,
            width: self.width,
            height: self.height,
            format: self.format.clone(),
            cover_thumb_id: self.cover_thumb_id.clone(),
            watched: existing.map(|r| r.watched).unwrap_or(false),
            last_position: existing.map(|r| r.last_position).unwrap_or(0),
            // rating：服务端 MediaItem 实体无 rating 列（S1.5 实证，响应恒不返回）——
            // DTO 为 None 时保留既有本地值，防本地分级/刮削回填值被整批投影清掉
            // （不回滚语义同 watched/last_position；真实来源待产品终裁，短期只保不清）。
            rating: self.rating.or_else(|| existing.and_then(|r| r.rating)),
            deleted: existing.map(|r| r.deleted).unwrap_or(false),
        }
    }
}

/// MEDIA-19 分页信封（Map 平铺 snake_case：page/size/total/items）。
/// page/size 缺失时按契约默认 1/50（服务端非数字静默回落，客户端同口径）。
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct MediaListDto {
    #[serde(default = "default_page")]
    pub page: i64,
    #[serde(default = "default_size")]
    pub size: i64,
    #[serde(default)]
    pub total: i64,
    #[serde(default)]
    pub items: Vec<MediaItemDto>,
}

fn default_page() -> i64 {
    1
}

fn default_size() -> i64 {
    DEFAULT_PAGE_SIZE
}

/// 媒体库 DTO（MEDIA-16，MediaLibrary 平铺实体，数组直出无信封）。
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryDto {
    pub id: String,
    pub name: String,
    /// 库类型（服务端字段名 `type`，Rust 关键字改名）。
    #[serde(rename = "type")]
    pub lib_type: Option<String>,
    #[serde(default, alias = "storage_path")]
    pub storage_path: Option<String>,
    #[serde(default, alias = "scan_cron")]
    pub scan_cron: Option<String>,
    #[serde(default, alias = "user_id")]
    pub user_id: Option<String>,
}

/// 分类 DTO（MEDIA-30，Category 平铺实体；item_count=含全部子孙的子树计数）。
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CategoryDto {
    pub id: String,
    pub name: String,
    #[serde(default, alias = "parent_id")]
    pub parent_id: Option<String>,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub sort: Option<i64>,
    #[serde(default, alias = "item_count")]
    pub item_count: Option<i64>,
}

/// MEDIA-18 扫描请求体（prefix 可省；None 时序列化为 `{}`）。
#[derive(Debug, Clone, Serialize)]
pub struct ScanBody {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prefix: Option<String>,
}

/// MEDIA-18 扫描结果（Map snake_case：prefix/scanned/added/refreshed/skipped）。
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct ScanResultDto {
    #[serde(default)]
    pub prefix: Option<String>,
    #[serde(default)]
    pub scanned: i64,
    #[serde(default)]
    pub added: i64,
    #[serde(default)]
    pub refreshed: i64,
    #[serde(default)]
    pub skipped: i64,
}

/// MEDIA-31 新建分类请求体（name 必填；parent_id 可省——None 时序列化不出现，
/// 同 M3-b ScanBody 的 skip 口径）。字段名按契约盘点 body 口径（name/parent_id）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CategoryCreateBody {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<String>,
}

impl CategoryCreateBody {
    /// 空 name（含纯空白）客户端先行拦截：MEDIA-31 服务端**无** name 校验
    /// （category.name NOT NULL，空 name 硬插→500），先行拦截省一趟必然失败的往返
    /// （同 update_media/search_metadata 的客户端前置口径）。
    pub fn validate(&self) -> Result<(), MediaError> {
        if self.name.trim().is_empty() {
            return Err(MediaError::Validation(
                "分类 name 必填（MEDIA-31：服务端无校验，NOT NULL→500，防呆拦截）".into(),
            ));
        }
        Ok(())
    }
}

/// MEDIA-32 更新分类请求体：契约只载明 name（**不提供 parent_id 移动**——未载明即不臆造，
/// UI 若需移动分类按缺口上报）。name None=空更新、空串（含纯空白）均被 validate 拦截。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct CategoryUpdateBody {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

impl CategoryUpdateBody {
    /// name None=空更新 / 空串均先行拦截：MEDIA-32 name 空串→服务端 400。
    pub fn validate(&self) -> Result<(), MediaError> {
        match self.name.as_deref() {
            Some(n) if !n.trim().is_empty() => Ok(()),
            _ => Err(MediaError::Validation(
                "分类 name 必填非空（MEDIA-32：空串→400）".into(),
            )),
        }
    }
}

/// 列表过滤参数（MEDIA-19 服务端 query：library_id/category_id；空串按服务端口径忽略）。
#[derive(Debug, Clone, Copy, Default)]
pub struct MediaListFilter<'a> {
    pub category_id: Option<&'a str>,
    pub library_id: Option<&'a str>,
}

impl<'a> MediaListFilter<'a> {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn category(mut self, id: &'a str) -> Self {
        self.category_id = Some(id);
        self
    }

    pub fn library(mut self, id: &'a str) -> Self {
        self.library_id = Some(id);
        self
    }

    /// page/size 之外的 query 参数对（键值均 String，供 &[(&str,&str)] 形参转换）。
    fn pairs(&self) -> Vec<(String, String)> {
        let mut v = Vec::new();
        if let Some(c) = self.category_id.filter(|s| !s.is_empty()) {
            v.push(("category_id".to_string(), c.to_string()));
        }
        if let Some(l) = self.library_id.filter(|s| !s.is_empty()) {
            v.push(("library_id".to_string(), l.to_string()));
        }
        v
    }
}

/// 扁平分类节点（UI 树渲染：depth 缩进、保序、item_count 透传）。
#[derive(Debug, Clone, PartialEq)]
pub struct CategoryNode {
    pub depth: usize,
    pub id: String,
    pub name: String,
    pub item_count: Option<i64>,
}

/// 分类树扁平化只读视图（服务端 DTO 与本地缓存行同一 traversal 口径，零转换拷贝）。
pub trait CategoryRef {
    fn id(&self) -> &str;
    fn parent_id(&self) -> Option<&str>;
    fn name(&self) -> &str;
    fn sort(&self) -> i64;
    fn item_count(&self) -> Option<i64>;
}

impl CategoryRef for CategoryDto {
    fn id(&self) -> &str {
        &self.id
    }
    fn parent_id(&self) -> Option<&str> {
        self.parent_id.as_deref()
    }
    fn name(&self) -> &str {
        &self.name
    }
    fn sort(&self) -> i64 {
        self.sort.unwrap_or(0)
    }
    fn item_count(&self) -> Option<i64> {
        self.item_count
    }
}

impl CategoryRef for db::categories::CategoryRow {
    fn id(&self) -> &str {
        &self.id
    }
    fn parent_id(&self) -> Option<&str> {
        self.parent_id.as_deref()
    }
    fn name(&self) -> &str {
        &self.name
    }
    fn sort(&self) -> i64 {
        self.sort
    }
    fn item_count(&self) -> Option<i64> {
        None // 缓存行无线计数（item_count 仅服务端响应携带，子树计数不回落本地表）
    }
}

/// 分类列表 → 有序扁平树（旧仓 flatten_categories 拍平，环保护强化）。
///
/// - 父在前、子缩进（depth）；同级按 (sort, name) 保序；
/// - **环保护**：visited 集合断环（parent 环/自环二次命中即剪断，函数必然终止）；
/// - **深度上限** MAX_CATEGORY_DEPTH 防爆栈；
/// - **不丢节点**：根遍历后按原列表顺序补扫未达节点（成环/自环脏数据不丢——
///   parent_id 无外键约束的旧档口，服务端 subtreeIds 同款 seen 防御）。
pub fn flatten_categories<T: CategoryRef>(cats: &[T]) -> Vec<CategoryNode> {
    let mut by_parent: HashMap<&str, Vec<&T>> = HashMap::new();
    for c in cats {
        let key = c.parent_id().filter(|p| !p.is_empty()).unwrap_or("");
        by_parent.entry(key).or_default().push(c);
    }
    for group in by_parent.values_mut() {
        group.sort_by(|a, b| (a.sort(), a.name()).cmp(&(b.sort(), b.name())));
    }
    let mut out: Vec<CategoryNode> = Vec::with_capacity(cats.len());
    let mut visited: HashSet<&str> = HashSet::new();
    // 第一遍：从根（parent 为空/不存在）DFS；visited 断环、深度上限防爆栈。
    walk("", 0, &by_parent, &mut visited, &mut out);
    // 第二遍：补扫未达节点（成环/自环/悬挂脏数据），每节点恰输出一次（不丢节点）。
    while visited.len() < cats.len() {
        let before = visited.len();
        for c in cats {
            if !visited.contains(c.id()) {
                visited.insert(c.id());
                out.push(CategoryNode {
                    depth: 0,
                    id: c.id().to_string(),
                    name: c.name().to_string(),
                    item_count: c.item_count(),
                });
                walk(c.id(), 1, &by_parent, &mut visited, &mut out);
            }
        }
        if visited.len() == before {
            break; // 防御：cats 有限本不会发生；兜底防死循环
        }
    }
    out
}

fn walk<'a, T: CategoryRef>(
    parent: &str,
    depth: usize,
    by_parent: &HashMap<&'a str, Vec<&'a T>>,
    visited: &mut HashSet<&'a str>,
    out: &mut Vec<CategoryNode>,
) {
    let Some(children) = by_parent.get(parent) else {
        return;
    };
    for c in children {
        if depth >= MAX_CATEGORY_DEPTH || !visited.insert(c.id()) {
            continue; // 深度超限或环上二次命中：剪断
        }
        out.push(CategoryNode {
            depth,
            id: c.id().to_string(),
            name: c.name().to_string(),
            item_count: c.item_count(),
        });
        walk(c.id(), depth + 1, by_parent, visited, out);
    }
}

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
async fn refresh_category_cache(pool: &SqlitePool, dto: &CategoryDto) -> Result<(), MediaError> {
    let row = category_to_row(dto);
    db::categories::refresh_categories(pool, &[row])
        .await
        .map_err(db_err)?;
    Ok(())
}

/// 分类删侧本地收敛（幂等硬删，0 行=本地已不存在，不报错；db 层预置原语薄封装）。
async fn remove_category_local(pool: &SqlitePool, id: &str) -> Result<(), MediaError> {
    db::categories::delete_category(pool, id)
        .await
        .map_err(db_err)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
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
}

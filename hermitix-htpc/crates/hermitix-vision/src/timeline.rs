//! timeline（M4-c，vision-lib-worker 施工）：时间线=年月分组网格/多维筛选/多选批量。
//! 页面 vision.timeline｜功能点 VIS-01/02/23｜契约锚点 04 §4.2 vision 组（dates GET+
//! photos GET，limit 1..500 默认 60+offset 无 total，T-VIS-01/03）+03 §4.2 vision.db。
//! 本地口径（14:26）：服务端 MySQL+S3=真相，本模块经 db photos 仓储做缓存镜像投影
//! （favorite 本地置顶列/favorite 服务端无实证）；分组标题按 taken_at 日粒度本地聚合。
//!
//! 【施工展开口径（契约盘点 §3 为唯一事实来源；与 04 旧稿冲突以盘点为准）】
//! - photos GET 回包 `{items:[Photo],date,limit,offset,filter?}`：**无 total**（04 卷
//!   page/size/total 记载作废，T-VIS-01/03）；滚动加载以「空批/短批终止」翻页（T-VIS-03）。
//! - Photo 实体 13 列（id/objectKey/fileSize/width/height/format/takenAt/thumbKey/
//!   galleryId/contentHash/categoriesCsv/tagsCsv/annoCount）自备 DTO 双轨解析；
//!   categoriesCsv/tagsCsv 为服务端聚合列——**禁作过滤键**（真过滤走 photo_categories
//!   表层，由 categories/tags 模块承担）。
//! - 筛选只拼盘点 Filters 列明的键（date/from/to/favorite/galleryId/categoryId/tagId），
//!   不认识的参数禁自造；服务端 query 命名按 upload 契约实证的 camelCase（galleryId）。
//! - favorite=本地置顶列（服务端无 favorite 实证、不同步）：本地 set_favorite 即骗 UI 态。
//! - VIS-23 多选批量经服务端点组合实现（相册成员增删/分类打标归 albums/categories
//!   模块的公开函数承担）；本模块只暴露「批量选择集」+本地预检，禁自造批量端点。
//! - EXIF 六列 camera/lens/iso/aperture/shutter/gps 服务端不承载（T-VIS-04）：整批
//!   投影时保留既有本地解析值（不回滚语义，同 media `to_row` 家族口径）。

use hermitix_net::Queue;
use serde::Deserialize;
use sqlx::SqlitePool;

use crate::client::{VisionClient, VisionError};
use crate::db;

/// sqlx 错误 → VisionError（DB 层失败归一 Internal，透传原文供排障；media 范本同口径）。
pub fn db_err(e: sqlx::Error) -> VisionError {
    VisionError::Internal(e.to_string())
}

/// VIS-01 photos GET：limit 契约默认 60（盘点 photos 行；服务端非数字静默回落同值）。
pub const DEFAULT_LIMIT: i64 = 60;

/// limit clamp 下边界。
pub const MIN_LIMIT: i64 = 1;

/// limit clamp 上边界（超出服务端 400，客户端先行收敛省一次必败往返）。
pub const MAX_LIMIT: i64 = 500;

/// VIS-01 photos GET：offset 契约默认 0（盘点 photos 行）。
pub const DEFAULT_OFFSET: i64 = 0;

/// limit 收敛（契约 1..500；默认 60 经此函数保持原样）。
pub fn clamp_limit(limit: i64) -> i64 {
    limit.clamp(MIN_LIMIT, MAX_LIMIT)
}

/// offset 收敛（负值归 0；服务端 offset 默认 0）。
pub fn clamp_offset(offset: i64) -> i64 {
    offset.max(0)
}

/// Photo DTO（盘点 §3 photos 行：Photo 实体平铺 camelCase；userId/createdAt 未列——
/// 按派工单自备 13 字段口径，不臆造补列）。
///
/// 命名双轨：L2 Jackson 默认 camelCase 实体；Map 信封/DLL snake_case 并存（sample 全
/// pending-live-capture，04 §2.1 双路识别精神）→ 逐字段 `alias` 同收 snake_case，
/// 两种形态均可解析（订正旧仓 camelCase-only 拍平，同 media `MediaItemDto` 口径）。
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PhotoDto {
    pub id: String,
    #[serde(default, alias = "object_key")]
    pub object_key: Option<String>,
    #[serde(default, alias = "file_size")]
    pub file_size: Option<i64>,
    #[serde(default)]
    pub width: Option<i64>,
    #[serde(default)]
    pub height: Option<i64>,
    #[serde(default)]
    pub format: Option<String>,
    /// 拍摄时间（EXIF 派生三字段之一；时间线排序/分组键）。
    #[serde(default, alias = "taken_at")]
    pub taken_at: Option<String>,
    #[serde(default, alias = "thumb_key")]
    pub thumb_key: Option<String>,
    /// 图库容器键（photos 表无对应列——`album_id` 是本地相册列，两回事；不投影）。
    #[serde(default, alias = "gallery_id")]
    pub gallery_id: Option<String>,
    #[serde(default, alias = "content_hash")]
    pub content_hash: Option<String>,
    /// 服务端聚合列（JOIN 拼接 csv）——禁作过滤键。
    #[serde(default, alias = "categories_csv")]
    pub categories_csv: Option<String>,
    /// 服务端聚合列（JOIN 拼接 csv）——禁作过滤键。
    #[serde(default, alias = "tags_csv")]
    pub tags_csv: Option<String>,
    #[serde(default, alias = "anno_count")]
    pub anno_count: i64,
}

impl PhotoDto {
    /// DTO → 缓存行（本地不回滚语义，同 media `MediaItemDto::to_row`）：
    /// - 服务端投影列（object_key/file_size/width/height/format/taken_at/thumb_key/
    ///   categories_csv/tags_csv/anno_count）整体覆写；
    /// - EXIF 六列 camera/lens/iso/aperture/shutter/gps 服务端不承载（T-VIS-04）→
    ///   保留既有本地解析值；
    /// - favorite 本地置顶列（服务端无实证、不同步）→ 保留既有本地值；
    /// - album_id/description/deleted/deleted_at/purge_after 本地列 → 保留既有值。
    pub fn to_row(&self, existing: Option<&db::photos::PhotoRow>) -> db::photos::PhotoRow {
        let mut row = existing
            .cloned()
            .unwrap_or_else(|| blank_photo_row(&self.id));
        row.id = self.id.clone();
        row.object_key = self.object_key.clone();
        row.file_size = self.file_size;
        row.width = self.width;
        row.height = self.height;
        row.format = self.format.clone();
        row.taken_at = self.taken_at.clone();
        row.thumb_key = self.thumb_key.clone();
        row.categories_csv = self.categories_csv.clone();
        row.anno_count = self.anno_count;
        row.tags_csv = self.tags_csv.clone();
        row
    }
}

/// 空白缓存行（本地无既有行时的投影基底；本地列全空/false）。
fn blank_photo_row(id: &str) -> db::photos::PhotoRow {
    db::photos::PhotoRow {
        id: id.to_string(),
        object_key: None,
        file_size: None,
        width: None,
        height: None,
        format: None,
        taken_at: None,
        thumb_key: None,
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
        album_id: None,
        description: None,
        deleted: false,
        deleted_at: None,
        purge_after: None,
    }
}

/// photos GET 分页信封（盘点：data=`{items,date,limit,offset,filter?}`；Map 平铺
/// snake_case 口径，date/limit/offset/filter 为服务端回显）。
///
/// **不设 total 字段**（04 卷 page/size/total 记载作废，T-VIS-01/03）：调用方按
/// 「空批/短批终止」翻页，禁凭不存在的 total 算页数。
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct PhotosPageDto {
    #[serde(default)]
    pub items: Vec<PhotoDto>,
    /// 服务端回显的筛选日期（YYYY-MM-DD；仅 date 筛选时非空）。
    #[serde(default)]
    pub date: Option<String>,
    /// 服务端回显的生效 limit（缺省按契约默认 60）。
    #[serde(default = "default_limit")]
    pub limit: i64,
    /// 服务端回显的生效 offset（缺省 0）。
    #[serde(default = "default_offset")]
    pub offset: i64,
    /// 服务端回显的筛选器名（可选）。
    #[serde(default)]
    pub filter: Option<String>,
}

fn default_limit() -> i64 {
    DEFAULT_LIMIT
}

fn default_offset() -> i64 {
    DEFAULT_OFFSET
}

/// 时间线筛选参数（盘点 photos/dates 行的 Filters 口径，只认列明键）：
/// date（YYYY-MM-DD）/from/to（区间）/favorite/galleryId/categoryId/tagId。
/// 空串值按服务端口径忽略（同 media `MediaListFilter`）；favorite=None=不限，
/// Some(true)=只要收藏，Some(false)=显式不限（均原样下发，客户端不识语义）。
#[derive(Debug, Clone, Copy, Default)]
pub struct TimelineFilter<'a> {
    pub date: Option<&'a str>,
    pub from: Option<&'a str>,
    pub to: Option<&'a str>,
    pub favorite: Option<bool>,
    pub gallery_id: Option<&'a str>,
    pub category_id: Option<&'a str>,
    pub tag_id: Option<&'a str>,
}

impl TimelineFilter<'_> {
    /// query 键值对（键名按服务端契约：date/from/to/favorite 单词 +
    /// galleryId/categoryId/tagId camelCase——upload 契约实证服务端 query 用 camelCase）。
    pub fn pairs(&self) -> Vec<(String, String)> {
        let mut v: Vec<(String, String)> = Vec::new();
        if let Some(d) = self.date.filter(|s| !s.is_empty()) {
            v.push(("date".to_string(), d.to_string()));
        }
        if let Some(f) = self.from.filter(|s| !s.is_empty()) {
            v.push(("from".to_string(), f.to_string()));
        }
        if let Some(t) = self.to.filter(|s| !s.is_empty()) {
            v.push(("to".to_string(), t.to_string()));
        }
        if let Some(fav) = self.favorite {
            v.push(("favorite".to_string(), fav.to_string()));
        }
        if let Some(g) = self.gallery_id.filter(|s| !s.is_empty()) {
            v.push(("galleryId".to_string(), g.to_string()));
        }
        if let Some(c) = self.category_id.filter(|s| !s.is_empty()) {
            v.push(("categoryId".to_string(), c.to_string()));
        }
        if let Some(t) = self.tag_id.filter(|s| !s.is_empty()) {
            v.push(("tagId".to_string(), t.to_string()));
        }
        v
    }
}

/// 时间线分组小节（年月分组标题；组内沿用传入序——输入已按置顶+时间倒序）。
#[derive(Debug, Clone, PartialEq)]
pub struct MonthSection {
    /// `YYYY-MM` 分组标题（taken_at 前 7 字符；无 taken_at 的照片归 `undated`）。
    pub month: String,
    pub photo_ids: Vec<String>,
}

/// taken_at → 年月分组键（`YYYY-MM`；None/空/长度不足 → `undated`）。
/// D23：`s[..7]` 裸字节切片在 taken_at 前 7 字节跨多字节字符边界时 panic
/// （utf-8 切片 panic 面；taken_at 数据来自本地缓存投影、公开 API 输入域不可假设
/// 恒为 ASCII 时间戳）→ 改 `get(..7)` Option 语义：非字符边界/长度不足均落
/// `undated` 兜底，不炸时间线渲染。
pub fn month_key(taken_at: Option<&str>) -> String {
    taken_at
        .filter(|s| s.len() >= 7)
        .and_then(|s| s.get(..7))
        .map(str::to_string)
        .unwrap_or_else(|| "undated".to_string())
}

/// 本地分页结果 → 年月分组（同月聚合单节；组间按首次出现序——置顶行可能跨月，
/// UI 层按 list_taken_dates 吸附锚重排序）。
pub fn group_by_month(rows: &[db::photos::PhotoBrief]) -> Vec<MonthSection> {
    let mut out: Vec<MonthSection> = Vec::new();
    for r in rows {
        let key = month_key(r.taken_at.as_deref());
        if let Some(sec) = out.iter_mut().find(|s| s.month == key) {
            sec.photo_ids.push(r.id.clone());
        } else {
            out.push(MonthSection {
                month: key,
                photo_ids: vec![r.id.clone()],
            });
        }
    }
    out
}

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

/// VIS-23 多选批量「批量选择集」（按加入序去重保序；UI 多选态载体）。
/// 批量动作（相册成员增删/分类打标）由 albums/categories 模块公开函数经服务端点组合
/// 实现——本类型只做选择态与本地预检，**禁自造批量端点**（盘点 45 路由无批量端点）。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PhotoSelection {
    ids: Vec<String>,
}

impl PhotoSelection {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn contains(&self, id: &str) -> bool {
        self.ids.iter().any(|i| i == id)
    }

    pub fn len(&self) -> usize {
        self.ids.len()
    }

    pub fn is_empty(&self) -> bool {
        self.ids.is_empty()
    }

    pub fn ids(&self) -> &[String] {
        &self.ids
    }

    pub fn clear(&mut self) {
        self.ids.clear();
    }

    /// 加入（幂等去重；已在集内不重复入列，保加入序）。
    pub fn add(&mut self, id: &str) {
        if !self.contains(id) {
            self.ids.push(id.to_string());
        }
    }

    /// 移除（不存在即无操作）。
    pub fn remove(&mut self, id: &str) {
        self.ids.retain(|i| i != id);
    }

    /// 切换（UI 多选条目点击）。
    pub fn toggle(&mut self, id: &str) {
        if self.contains(id) {
            self.remove(id);
        } else {
            self.add(id);
        }
    }
}

/// 本地预检：剔除本地缓存中不存在/已软删的 id（防批量动作向服务端推幽灵 id）。
/// 冷缓存（本地照片整表空）无法核验 → 原样放行，由服务端 404/400 收敛。
pub async fn verify_existing(
    pool: &SqlitePool,
    selection: &PhotoSelection,
) -> Result<PhotoSelection, VisionError> {
    let warm = !db::photos::list_taken_dates(pool)
        .await
        .map_err(db_err)?
        .is_empty();
    if !warm {
        return Ok(selection.clone());
    }
    let mut kept = PhotoSelection::new();
    for id in selection.ids() {
        if let Some(row) = db::photos::get_photo(pool, id).await.map_err(db_err)? {
            if !row.deleted {
                kept.add(id);
            }
        }
    }
    Ok(kept)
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

    fn photo_dto(id: &str) -> PhotoDto {
        PhotoDto {
            id: id.to_string(),
            object_key: Some(format!("vision/{id}.jpg")),
            file_size: Some(2048),
            width: Some(1920),
            height: Some(1080),
            format: Some("jpg".to_string()),
            taken_at: Some("2026-11-01T10:00:00.000Z".to_string()),
            thumb_key: Some(format!("thumb-{id}")),
            gallery_id: Some("g-1".to_string()),
            content_hash: Some(format!("hash-{id}")),
            categories_csv: None,
            tags_csv: None,
            anno_count: 0,
        }
    }

    fn photo_row(id: &str, taken_at: &str, favorite: bool) -> db::photos::PhotoRow {
        db::photos::PhotoRow {
            id: id.to_string(),
            object_key: Some(format!("vision/{id}.jpg")),
            file_size: Some(2048),
            width: Some(1920),
            height: Some(1080),
            format: Some("jpg".to_string()),
            taken_at: Some(taken_at.to_string()),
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
            favorite,
            album_id: None,
            description: None,
            deleted: false,
            deleted_at: None,
            purge_after: None,
        }
    }

    /// photos GET 回包 camelCase 实体 + 信封回显（date/limit/offset/filter）；
    /// 无 total 字段（T-VIS-01/03：结构体不设该列，缺省亦不影响解析）。
    #[tokio::test]
    async fn photos_page_dto_parses_camel_case_envelope() {
        let raw = r#"{"items":[
            {"id":"p1","objectKey":"vision/a.jpg","fileSize":2048,"width":1920,"height":1080,
             "format":"jpg","takenAt":"2026-11-01T09:30:00.000Z","thumbKey":"thumb-p1",
             "galleryId":"g1","contentHash":"abc","categoriesCsv":"c1;c2","tagsCsv":"t1","annoCount":2},
            {"id":"p2","objectKey":null,"fileSize":null,"width":null,"height":null,
             "format":null,"takenAt":null,"thumbKey":null,"galleryId":null,"contentHash":null,
             "categoriesCsv":null,"tagsCsv":null,"annoCount":0}
        ],"date":"2026-11-01","limit":60,"offset":120,"filter":"date"}"#;
        let page: PhotosPageDto = serde_json::from_str(raw).expect("photos 回包应可解析");
        assert_eq!(page.items.len(), 2);
        let p = &page.items[0];
        assert_eq!(p.id, "p1");
        assert_eq!(p.object_key.as_deref(), Some("vision/a.jpg"));
        assert_eq!(p.file_size, Some(2048));
        assert_eq!(p.taken_at.as_deref(), Some("2026-11-01T09:30:00.000Z"));
        assert_eq!(p.gallery_id.as_deref(), Some("g1"));
        assert_eq!(p.content_hash.as_deref(), Some("abc"));
        assert_eq!(p.categories_csv.as_deref(), Some("c1;c2"));
        assert_eq!(p.tags_csv.as_deref(), Some("t1"));
        assert_eq!(p.anno_count, 2);
        assert_eq!(page.date.as_deref(), Some("2026-11-01"));
        assert_eq!(page.limit, 60);
        assert_eq!(page.offset, 120);
        assert_eq!(page.filter.as_deref(), Some("date"));
        // 服务端 null → None（第二项全 null 可选列）。
        let q = &page.items[1];
        assert!(q.object_key.is_none() && q.taken_at.is_none() && q.gallery_id.is_none());
        assert_eq!(q.anno_count, 0);
    }

    /// 同载荷 snake_case 字段名（盘点列口径）也应可解析（alias 双收）。
    #[tokio::test]
    async fn photo_dto_parses_snake_case_aliases() {
        let dto: PhotoDto = serde_json::from_str(
            r#"{"id":"p9","object_key":"vision/x.jpg","file_size":9,"taken_at":"2026-10-31T10:00:00.000Z",
                "thumb_key":"t9","gallery_id":"g9","content_hash":"h9","categories_csv":"c9",
                "tags_csv":"t9","anno_count":1}"#,
        )
        .unwrap();
        assert_eq!(dto.object_key.as_deref(), Some("vision/x.jpg"));
        assert_eq!(dto.file_size, Some(9));
        assert_eq!(dto.taken_at.as_deref(), Some("2026-10-31T10:00:00.000Z"));
        assert_eq!(dto.thumb_key.as_deref(), Some("t9"));
        assert_eq!(dto.gallery_id.as_deref(), Some("g9"));
        assert_eq!(dto.anno_count, 1);
    }

    /// 缺省信封字段回落契约默认（limit=60/offset=0）；空/裸对象均可解析。
    #[tokio::test]
    async fn photos_page_dto_defaults_on_missing_fields() {
        let page: PhotosPageDto = serde_json::from_str(r#"{"items":[]}"#).unwrap();
        assert_eq!(page.limit, 60);
        assert_eq!(page.offset, 0);
        assert!(page.date.is_none() && page.filter.is_none());
        let page2: PhotosPageDto = serde_json::from_str("{}").unwrap();
        assert_eq!((page2.limit, page2.offset), (60, 0));
        assert!(page2.items.is_empty());
    }

    /// limit clamp 1..500（默认 60 原样）+ offset 负值归 0。
    #[test]
    fn clamp_limit_offset_boundaries() {
        assert_eq!(clamp_limit(60), 60);
        assert_eq!(clamp_limit(0), 1);
        assert_eq!(clamp_limit(-7), 1);
        assert_eq!(clamp_limit(1), 1);
        assert_eq!(clamp_limit(500), 500);
        assert_eq!(clamp_limit(501), 500);
        assert_eq!(clamp_offset(-3), 0);
        assert_eq!(clamp_offset(0), 0);
        assert_eq!(clamp_offset(120), 120);
    }

    /// 筛选 query 只拼盘点 Filters 列明键；空串忽略；favorite 布尔小写序列化。
    #[test]
    fn filter_pairs_emit_only_known_keys() {
        let f = TimelineFilter {
            date: Some("2026-11-01"),
            from: Some("2026-10-01"),
            to: Some("2026-11-30"),
            favorite: Some(true),
            gallery_id: Some("g1"),
            category_id: Some("c1"),
            tag_id: Some("t1"),
        };
        assert_eq!(
            f.pairs(),
            vec![
                ("date".to_string(), "2026-11-01".to_string()),
                ("from".to_string(), "2026-10-01".to_string()),
                ("to".to_string(), "2026-11-30".to_string()),
                ("favorite".to_string(), "true".to_string()),
                ("galleryId".to_string(), "g1".to_string()),
                ("categoryId".to_string(), "c1".to_string()),
                ("tagId".to_string(), "t1".to_string()),
            ]
        );
        // 空串值忽略；favorite=false 显式下发；默认全空 → 零参数。
        let partial = TimelineFilter {
            date: Some(""),
            from: None,
            favorite: Some(false),
            ..Default::default()
        };
        assert_eq!(
            partial.pairs(),
            vec![("favorite".to_string(), "false".to_string())]
        );
        assert!(TimelineFilter::default().pairs().is_empty());
    }

    /// 投影不回滚语义：EXIF 六列/favorite/album_id/description/deleted 保留既有本地值，
    /// 服务端列整体覆写（media to_row 家族口径；T-VIS-04）。
    #[tokio::test]
    async fn project_page_preserves_local_columns() {
        let pool = pool().await;
        // 既有本地行：EXIF 六列 + favorite + album_id + description 全有本地值。
        let mut seeded = photo_row("p1", "2026-11-01T10:00:00.000Z", true);
        seeded.camera = Some("Sony A7IV".into());
        seeded.lens = Some("FE 24-70".into());
        seeded.iso = Some(400);
        seeded.aperture = Some("f/2.8".into());
        seeded.shutter = Some("1/250".into());
        seeded.gps = Some("31.23,121.47".into());
        seeded.album_id = Some("alb-1".into());
        seeded.description = Some("海边落日".into());
        db::photos::upsert_photos(&pool, &[seeded]).await.unwrap();
        // 服务端单页（无 EXIF/favorite 列）投影。
        let page: PhotosPageDto = serde_json::from_str(
            r#"{"items":[{"id":"p1","objectKey":"vision/new.jpg","fileSize":999,"annoCount":3}],
               "limit":60,"offset":0}"#,
        )
        .unwrap();
        assert_eq!(project_page(&pool, &page).await.unwrap(), 1);
        let row = db::photos::get_photo(&pool, "p1").await.unwrap().unwrap();
        assert_eq!(
            row.object_key.as_deref(),
            Some("vision/new.jpg"),
            "服务端列覆写"
        );
        assert_eq!(row.file_size, Some(999));
        assert_eq!(row.anno_count, 3);
        assert!(row.favorite, "favorite 本地置顶列不被整批投影清掉");
        assert_eq!(
            row.camera.as_deref(),
            Some("Sony A7IV"),
            "EXIF 本地解析值保留"
        );
        assert_eq!(row.iso, Some(400));
        assert_eq!(row.album_id.as_deref(), Some("alb-1"));
        assert_eq!(row.description.as_deref(), Some("海边落日"));
        // 新行（本地无既有）：EXIF/favorite 落空值（等服务端投影 + 本地解析回填）。
        let page2: PhotosPageDto =
            serde_json::from_str(r#"{"items":[{"id":"p2","objectKey":"v/2.jpg"}]}"#).unwrap();
        project_page(&pool, &page2).await.unwrap();
        let fresh = db::photos::get_photo(&pool, "p2").await.unwrap().unwrap();
        assert!(!fresh.favorite && fresh.camera.is_none());
        assert!(!fresh.deleted);
    }

    /// 本地分页口径：排 deleted + favorite 置顶 + taken_at 倒序 + limit/offset。
    #[tokio::test]
    async fn local_page_orders_favorite_first_excludes_deleted() {
        let pool = pool().await;
        let rows = vec![
            photo_row("p1", "2026-11-01T10:00:00.000Z", false),
            photo_row("p2", "2026-11-02T10:00:00.000Z", false),
            photo_row("p3", "2026-11-03T10:00:00.000Z", false),
            photo_row("p4", "2026-11-04T10:00:00.000Z", false),
        ];
        db::photos::upsert_photos(&pool, &rows).await.unwrap();
        db::photos::soft_delete(&pool, "p4", "2026-12-04T00:00:00.000Z")
            .await
            .unwrap();
        set_favorite_local(&pool, "p1", true).await.unwrap();
        let ids: Vec<String> = local_page(&pool, 10, 0)
            .await
            .unwrap()
            .into_iter()
            .map(|b| b.id)
            .collect();
        assert_eq!(ids, vec!["p1", "p3", "p2"]);
        let page = local_page(&pool, 1, 1).await.unwrap();
        assert_eq!(page.len(), 1);
        assert_eq!(page[0].id, "p3");
        // 不存在 id：影响 0 行。
        assert_eq!(set_favorite_local(&pool, "nope", true).await.unwrap(), 0);
    }

    /// 读侧优先：本地缓存命中直接返回（不发请求）；offset 越界=末页之后不回源。
    /// （connect 只装配客户端不发请求；本地非空路径不触网。）
    #[tokio::test]
    async fn timeline_page_local_first_hits_cache() {
        let pool = pool().await;
        db::photos::upsert_photos(&pool, &[photo_row("p1", "2026-11-01T10:00:00.000Z", false)])
            .await
            .unwrap();
        let client = VisionClient::connect("192.168.1.10")
            .await
            .expect("connect");
        let filter = TimelineFilter::default();
        let page = timeline_page(&client, &pool, &filter, 60, 0).await.unwrap();
        assert_eq!(page.len(), 1);
        assert_eq!(page[0].id, "p1");
        let beyond = timeline_page(&client, &pool, &filter, 60, 999)
            .await
            .unwrap();
        assert!(beyond.is_empty(), "缓存热+该页空=末页之后，不回源");
    }

    /// 年月分组（YYYY-MM 标题）+ undated 兜底 + 日粒度吸附锚 local_taken_dates。
    #[tokio::test]
    async fn group_by_month_sections_and_dates_anchor() {
        let pool = pool().await;
        let rows = vec![
            photo_row("p1", "2026-11-03T10:00:00.000Z", false),
            photo_row("p2", "2026-11-01T18:00:00.000Z", false),
            photo_row("p3", "2026-10-31T09:00:00.000Z", false),
            photo_row("p4", "2025-12-31T23:00:00.000Z", false),
        ];
        db::photos::upsert_photos(&pool, &rows).await.unwrap();
        let local = local_page(&pool, 60, 0).await.unwrap();
        let sections = group_by_month(&local);
        let titled: Vec<&str> = sections.iter().map(|s| s.month.as_str()).collect();
        assert_eq!(titled, vec!["2026-11", "2026-10", "2025-12"]);
        assert_eq!(sections[0].photo_ids, vec!["p1", "p2"], "组内沿用倒序");
        // 无 taken_at 的照片归 undated（SQLite DESC 下 NULL 落末位）。
        let mut undated = photo_row("p9", "2026-11-01T10:00:00.000Z", false);
        undated.taken_at = None;
        db::photos::upsert_photos(&pool, &[undated]).await.unwrap();
        let again = group_by_month(&local_page(&pool, 60, 0).await.unwrap());
        assert!(again
            .iter()
            .any(|s| s.month == "undated" && s.photo_ids == vec!["p9".to_string()]));
        // 吸附锚：日粒度 DISTINCT 降序（list_taken_dates）。
        assert_eq!(
            local_taken_dates(&pool).await.unwrap(),
            vec![
                "2026-11-03".to_string(),
                "2026-11-01".to_string(),
                "2026-10-31".to_string(),
                "2025-12-31".to_string(),
            ]
        );
        // month_key 单元口径。
        assert_eq!(month_key(Some("2026-11-01T10:00:00.000Z")), "2026-11");
        assert_eq!(month_key(None), "undated");
        assert_eq!(month_key(Some("")), "undated");
        assert_eq!(month_key(Some("2026")), "undated", "长度不足 7 视同无日期");
        // D23：前 7 字节跨多字节字符边界不 panic，落 undated 兜底。
        assert_eq!(month_key(Some("日本語タイムラインx")), "undated");
        assert_eq!(
            month_key(Some("2026年11月1日撮影")),
            "2026年",
            "边界内正常取前 7 字节（=2026年 7 字节恰为字符边界）"
        );
    }

    /// VIS-23 批量选择集：toggle 去重保序 + 本地预检（幽灵 id 剔除；冷缓存放行）。
    #[tokio::test]
    async fn selection_set_and_local_precheck() {
        let pool = pool().await;
        let mut sel = PhotoSelection::new();
        assert!(sel.is_empty());
        sel.add("p1");
        sel.add("p2");
        sel.add("p1"); // 幂等去重
        assert_eq!(sel.len(), 2);
        assert_eq!(
            sel.ids(),
            &["p1".to_string(), "p2".to_string()],
            "按加入序保序"
        );
        assert!(sel.contains("p2"));
        sel.toggle("p2");
        assert!(!sel.contains("p2"));
        sel.toggle("p3");
        assert!(sel.contains("p3"));
        sel.remove("p9"); // 不存在即无操作
        assert_eq!(sel.len(), 2);
        sel.clear();
        assert!(sel.is_empty());

        // 冷缓存（本地空）：无法核验 → 原样放行（服务端 404 收敛）。
        let mut cold = PhotoSelection::new();
        cold.add("ghost");
        assert_eq!(
            verify_existing(&pool, &cold).await.unwrap().ids(),
            cold.ids()
        );

        // 热缓存：本地不存在/已软删的 id 被剔除。
        let mut del = photo_row("p2", "2026-11-02T10:00:00.000Z", false);
        del.deleted = true;
        db::photos::upsert_photos(
            &pool,
            &[photo_row("p1", "2026-11-01T10:00:00.000Z", false), del],
        )
        .await
        .unwrap();
        let mut warm = PhotoSelection::new();
        warm.add("p1");
        warm.add("p2");
        warm.add("ghost");
        let kept = verify_existing(&pool, &warm).await.unwrap();
        assert_eq!(kept.ids(), &["p1".to_string()]);
    }

    /// DTO → 行 的列映射单元（服务端列覆写基底由 blank 行提供）。
    #[tokio::test]
    async fn photo_dto_to_row_maps_server_columns() {
        let dto = photo_dto("p1");
        // DTO 层 galleryId 有值（photos 表无对应列，不投影）。
        assert_eq!(dto.gallery_id.as_deref(), Some("g-1"));
        let row = dto.to_row(None);
        assert_eq!(row.id, "p1");
        assert_eq!(row.object_key.as_deref(), Some("vision/p1.jpg"));
        assert_eq!(row.taken_at.as_deref(), Some("2026-11-01T10:00:00.000Z"));
        assert_eq!(row.anno_count, 0);
        // 空白基底：本地列全空/false。
        assert!(!row.favorite);
        assert!(!row.deleted);
        assert!(row.camera.is_none() && row.album_id.is_none() && row.description.is_none());
        // 既有行：favorite 本地置顶列保留（不回滚语义）。
        let existing = photo_row("p1", "2026-11-01T10:00:00.000Z", true);
        let merged = dto.to_row(Some(&existing));
        assert!(merged.favorite, "既有本地置顶列保留");
        assert_eq!(merged.anno_count, 0);
    }
}

// vision timeline types (rule-22 split)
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

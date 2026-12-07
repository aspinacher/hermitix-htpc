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

pub mod api;
pub mod month;
pub mod selection;
pub mod types;

#[allow(unused_imports)]
pub use api::{
    fetch_dates, fetch_page, local_page, local_taken_dates, project_page, refresh_timeline,
    set_favorite_local, timeline_page,
};
#[allow(unused_imports)]
pub use month::{group_by_month, month_key, MonthSection};
#[allow(unused_imports)]
pub use selection::{verify_existing, PhotoSelection};
#[allow(unused_imports)]
pub use types::{
    clamp_limit, clamp_offset, PhotoDto, PhotosPageDto, TimelineFilter, DEFAULT_LIMIT,
    DEFAULT_OFFSET, MAX_LIMIT, MIN_LIMIT,
};

#[path = "timeline/tests.rs"]
#[cfg(test)]
mod tests;

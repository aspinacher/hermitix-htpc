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

pub mod api;
pub mod common;
pub mod dto;
pub mod tree;

pub use api::{
    cache_categories, cache_items, category_to_row, create_category, delete_category, fetch_all,
    fetch_categories, fetch_libraries, fetch_page, local_category_tree, local_first_frame,
    refresh_category_cache, remove_category_local, scan_library, sync_categories, sync_library,
    update_category,
};
pub use common::{db_err, DEFAULT_PAGE_SIZE, MAX_CATEGORY_DEPTH, MAX_FETCH_PAGES};
pub use dto::{
    CategoryCreateBody, CategoryDto, CategoryUpdateBody, LibraryDto, MediaItemDto, MediaListDto,
    MediaListFilter, ScanBody, ScanResultDto,
};
pub use tree::{flatten_categories, CategoryNode, CategoryRef};

#[path = "library/tests.rs"]
#[cfg(test)]
mod tests;

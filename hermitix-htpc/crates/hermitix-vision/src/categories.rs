//! categories（M4-c，vision-albums-worker 施工）：分类管理=分类树增删改+打标+标签体系。
//! 页面 vision.categories｜功能点 VIS-21/32｜契约锚点 categories 端点组+gallery/{id}/categories
//! 物理组+category/{id} 物理 PUT/DELETE+photo/{photoId}/move+tags 六端点。
//! 物理 category 改名=服务端目录迁移+object_key/thumb_key 回写（client 只发请求，禁本地推演结果）；
//! categories_csv/tags_csv 为服务端聚合列禁作过滤键（03 §4.2 实证，真过滤走 photo_categories/photo_tags）。
//!
//! 契约锚点（事实来源=docs/需求文档/领域细分/图片领域/契约盘点.md §3 十二列盘点表）：
//! - categories 族（逻辑分类）：
//!   `GET /api/vision/categories` List<Category{id,userId,name,color,sort,createdAt,photoCount}>
//!   全量（listByUser 按 user_id，photo_count=链接表子查询）；
//!   `POST /api/vision/categories` body `{name,color?}` 回 200 Category 实体（name 必填 ≤255，
//!   本地先行拦截防呆）；
//!   `PUT /api/vision/categories/{id}` body `{name?,color?}` 部分更新（回 Category 实体；
//!   创建者所有权 403→VisionError::Forbidden，客户端不本地判属主）；
//!   `DELETE /api/vision/categories/{id}` **204 无体**（逻辑删：解绑 photo_links+删行，不动物体）；
//!   `POST /api/vision/categories/{id}/photos` body `{photoIds:[...]}` 回
//!   `{categoryId,added,alreadyMarked,unknown[]}`（批量幂等标记；未知 photoId 计入 unknown
//!   不中断——客户端如实呈现 unknown 列表，本地投影照抄「unknown 不 link」收敛）；
//!   `DELETE /api/vision/categories/{id}/photos/{photoId}` **204 无体**。
//! - 分类物理联动族（V2.1，物理目录语义）：
//!   `GET /api/vision/gallery/{id}/categories` List<Category>；**photo_count=物理目录前缀计数=
//!   物理真相口径**（doc 注明与逻辑 categories GET 的 photoCount（链接表子查询）语义差异）；
//!   `POST /api/vision/gallery/{id}/categories` body `{name}` 回 200 Category 实体（物理建子目录
//!   +.keep 哨兵；同名 409；禁路径分隔符本地预检）；
//!   `PUT /api/vision/category/{id}` body `{name}`：改名=服务端目录迁移+object_key/thumb_key
//!   回写+旧哨兵清理（`VisionSyncService.moveCategoryPhotos`）——**client 只发请求，禁本地推演
//!   迁移结果**（本地仅按回包 Category 实体投影缓存）；存储降级 502→VisionError::External；
//!   `DELETE /api/vision/category/{id}` 回 `{deleted:cid}`（物理删：目录非空 remaining>0
//!   服务端 422 拒绝→如实呈现，**禁客户端预清空**）；
//!   `POST /api/vision/photo/{photoId}/move` body `{categoryId?,categoryName?}` 回 **Photo 实体**
//!   （04 §4.2「{ok}」记载作废）；物理+逻辑联动对象/缩略图迁移+分类链接替换；
//!   categoryId/categoryName 皆空=移回图库根。
//! - 标签六端点：
//!   `GET /api/vision/gallery/{id}/tags` List<Tag{id,galleryId,name,createdAt,photoCount}>；
//!   `POST /api/vision/gallery/{id}/tags` body `{name}` 回 Tag 实体 200（同名幂等返回既有
//!   findByName 命中即回；name ≤64、禁 csv 分隔符本地预检）；
//!   `DELETE /api/vision/tag/{tagId}` 回 `{deleted:tagId}`（级联解绑 photo_tag）；
//!   `GET /api/vision/photo/{photoId}/tags` List<Tag>（viewer+）；
//!   `POST /api/vision/photo/{photoId}/tags` body `{names:[...]}` 回 **List<Tag>**（按名 upsert
//!   +link，返回该照片全部标签；空 names 服务端 400——本地先行拦截）；
//!   `DELETE /api/vision/photo/{photoId}/tag/{tagId}` 回 **List<Tag>**（解绑后剩余标签，**非 204**）。
//! - 铁律：categories_csv/tags_csv 是服务端聚合列**禁作过滤键**（真过滤走 db photo_categories/
//!   photo_tags 本地投影）；本地缓存经 db categories/tags 仓储投影。

pub mod api;
pub use api::{
    add_photo_tags, create_category, create_gallery_category, create_gallery_tag, delete_category,
    delete_category_local, delete_physical_category, delete_tag, delete_tag_local,
    fetch_categories, fetch_gallery_categories, fetch_gallery_tags, fetch_photo_tags,
    mark_category_photos, move_photo, project_category_marks, project_moved_photo,
    project_photo_tags, remove_photo_tag, rename_physical_category, unmark_category_photo,
    update_category,
};
pub mod dto;
pub mod mapping;
pub use mapping::{
    cache_categories, cache_category, cache_tag, cache_tags, category_to_row, local_categories,
    local_categories_by_photo, local_tags, local_tags_by_photo, sync_categories, tag_to_row,
};

#[path = "categories/tests.rs"]
#[cfg(test)]
mod tests;

//! albums（M4-c，vision-albums-worker 施工）：图库相册=相册/智能分组/连拍浏览与管理。
//! 页面 vision.albums｜功能点 VIS-03/05/23｜契约锚点 albums 族（POST 回 200 非 201）+gallery/members 族。
//! D-VIS-03（已修复，SEC-01/bc3b231）：albums/{id}/photos GET 服务端已补属主校验
//! （缺失 404/非属主 403/属主 200，`VisionEndpoints.java:718-731`），客户端不本地补校验
//! 逻辑只如实呈现；D-VIS-02：删图库=DB 级联硬删无恢复（客户端加强确认二次提示）。
//! 批量操作（VIS-23）经相册成员增删+分类打标组合实现，服务端无批量端点禁臆造。
//!
//! 契约锚点（事实来源=docs/需求文档/领域细分/图片领域/契约盘点.md §3 十二列盘点表）：
//! - `GET /api/vision/albums`：List<Album{id,userId,name,createdAt,photoCount}> 全量无分页，
//!   ORDER BY created_at DESC、按 user_id 过滤（服务端口径，客户端不二次过滤）。
//! - `POST /api/vision/albums` body `{name}`：**Album 实体回 200 非 201**（create 落 AlbumDto）；
//!   name 必填 ≤255 字符、禁 csv 分隔符（`;;` 与单竖线）——本地先行拦截（同 media 分类空 name
//!   拦截范本口径：省一趟必然失败的往返，非禁臆造服务端校验）。
//! - `PUT /api/vision/albums/{id}` body `{name}`：rename 回 Album 实体（非 {ok}）；仅创建者可改，
//!   非属主服务端 403（net_to_vision → VisionError::Forbidden，客户端不本地判属主）。
//! - `DELETE /api/vision/albums/{id}`：**204 无体**（级联删 album_photo 链接；相册为逻辑集合
//!   不动物体）→ `delete_req::<Value>` 得 Ok(None) 即成功（detail 双形态分流口径）。
//! - `GET /api/vision/albums/{id}/photos`：List<Photo> 全量（album_photo JOIN）。**D-VIS-03
//!   已修复（SEC-01/bc3b231）**：服务端 handler 现先 findById 缺失 404、非属主 403
//!   （`VisionEndpoints.java:718-731`）后 listPhotos——属主隔离由服务端收口，客户端不本地
//!   补校验逻辑、只如实呈现（403→VisionError::Forbidden，404→VisionError::NotFound）。
//! - `POST /api/vision/albums/{id}/photos` body `{photoId}` 回
//!   `{albumId,photoId,alreadyLinked}`（uk_vision_album_photo 唯一索引+预查幂等）。
//! - `DELETE /api/vision/albums/{id}/photos/{photoId}`：**204 无体**。
//! - 图库族（galleries 为多用户共享容器，物理目录语义）：
//!   `GET /api/vision/galleries` List<Gallery{id,ownerId,name,prefix,createdAt,myRole}> 全量；
//!   `POST /api/vision/galleries` body `{name}` 回 200 Gallery 实体，同名 409
//!   （→ VisionError::Conflict 刷新重试），禁路径分隔符与 `..`（本地预检）；
//!   `PUT /api/vision/gallery/{id}` body `{name}`（name=父文件夹名物理联动，owner only）；
//!   `DELETE /api/vision/gallery/{id}` query `deleteFiles=false|true` 回
//!   `{deleted,filesDeleted:bool}`——**D-VIS-02**：
//!   DB 级联硬删（照片/批注/分类/标签/链接/成员全删）无恢复路径 → 客户端删库操作经
//!   `GalleryDeleteAck` 显式确认票据门（UI 二次提示后方可取票），doc 注明**不替代数据恢复**；
//!   `GET/POST /api/vision/gallery/{id}/members` List<GalleryMember{galleryId,userId,role}> /
//!   body `{userId,role}` 回 `{galleryId,userId,role}`（幂等 upsert；role∈owner/editor/viewer
//!   本地校验，越界服务端 422；owner only）；
//!   `DELETE /api/vision/gallery/{id}/members/{userId}` 回 `{removed,member}`（禁自移 owner=422）。
//! - VIS-23 批量操作：服务端无批量端点（**禁臆造**）→ 本模块提供 `PhotoSelection` 选择集
//!   （本地预检：空集/空白 id 拦截、保序去重）+ `run_batch` 逐条编排（串行、失败续跑、
//!   汇总 `BatchSummary`），经相册成员增删落地。
//!
//! 本地缓存镜像（14:26 裁决：服务端 MySQL+S3=唯一真相，本地 SQLite=缓存投影）：
//! albums 列表/照片归属经 db albums 仓储（upsert_albums/list_albums/clear_album_membership/
//! delete_album）投影；照片归属单列表达=photos.album_id（无 album 联结表，db-02 §3.3 口径）。

pub mod api;
pub mod dto;
pub mod mapping;

pub use api::{
    add_album_photo, batch_add_to_album, batch_remove_from_album, create_album, create_gallery,
    delete_album, delete_gallery, fetch_album_photos, fetch_albums, fetch_galleries,
    fetch_gallery_members, project_album_link, project_album_unlink, remove_album_local,
    remove_album_photo, remove_gallery_member, rename_album, rename_gallery, run_batch,
    upsert_gallery_member,
};
pub use dto::{
    AlbumDto, AlbumNameBody, AlbumPhotoAddBody, AlbumPhotoDto, AlbumPhotoLinkDto, BatchOutcome,
    BatchSummary, BoolOrId, GalleryDeleteAck, GalleryDeleteResultDto, GalleryDto,
    GalleryMemberBody, GalleryMemberDto, GalleryMemberRemoveDto, GalleryNameBody, PhotoSelection,
    ALBUM_NAME_MAX_LEN, GALLERY_DELETE_NOTICE_VERSION,
};
pub use mapping::{
    album_to_row, cache_album, cache_albums, local_album_photos, local_albums, sync_albums,
};

#[path = "albums/tests.rs"]
#[cfg(test)]
mod tests;

//! viewer（M4-c，vision-lib-worker 施工）：查看器=缩放/平移/旋转/批注/信息面板。
//! 页面 vision.viewer｜功能点 VIS-11/12/21/22｜契约锚点 annotations 端点族+
//! photo/{id} 聚合详情+thumb presign JSON+original 裸字节（VISION-05 走 client::stream_get）。
//! 缩略图/原图批量字节经 net::download::DownloadEngine（全域唯一下载实现，B1）；
//! 旋转/翻转为客户端视图态（VIS-12 实证客户端侧，无服务端写端点，禁臆造）；
//! EXIF 六列+favorite 本地列经 db photos 仓储承接；VIS-16 解说兜底源=annotations（T-VIS-05）。
//!
//! 【施工展开口径（契约盘点 §3 为唯一事实来源；与 04 旧稿冲突以盘点为准）】
//! - photo/{id} GET 回聚合 `{photo,categories[],annotations[]}`（读隔离 viewer+）；
//!   回包**无 description 字段**（T-VIS-05 实证）→ VIS-16 解说兜底源=annotations 全文。
//! - thumb GET 回 presign JSON `{photoId,thumb,url,expiresInSeconds}`（TTL 900s；
//!   **禁按 jpeg 二进制解析**，04 旧稿作废 T-VIS-01）；full=true 回原图 presign；
//!   无 thumb 回落 objectKey。字节拉取双轨：批量=presign URL + DownloadEngine（B1），
//!   单张原图流式=client.stream_get（VISION-05 raw octet-stream；chunk 回调为同步
//!   FnMut、禁在闭包内 await——边收边写的 File 句柄方案归调用方按需自建）。
//! - 批注 CRUD：region **平铺归一化 0..1 四字段**（禁嵌套 {x,y,w,h}，T-VIS-01）；
//!   POST photo/{id}/annotations（body ≤60000 字节本地预检）；GET 回 {items:[]}；
//!   PUT annotation/{id} **仅 body 可改、region 不可改**（body struct 只放 body 字段，
//!   从结构上禁传 region）；DELETE annotation/{id}=204 无体（Ok(None)=正常成功态）。
//!   本地缓存经 db annotations 仓储（insert/update/soft_delete/list_by_photo；
//!   payload=JSON {body,region 四字段}）。
//! - VIS-12 旋转/翻转=客户端视图态：盘点 photo 写端点族（convert/move/upload）无
//!   transform 动作——禁臆造写端点；会话态仅存于 ViewerTransform，刷新即重置。
//! - 信息面板：EXIF 六列 + favorite 服务端不承载（T-VIS-04；update_exif/set_favorite
//!   承接本地写真）。

pub mod api;
pub mod panel;
pub mod transform;
pub mod types;

#[allow(unused_imports)]
pub use api::{
    body_from_payload, captions_from_detail, create_annotation, delete_annotation, fetch_detail,
    fetch_thumb_presign, list_annotations, local_annotations, local_captions, stream_original,
    stream_original_to_file, submit_byte_download, update_annotation,
};
#[allow(unused_imports)]
pub use panel::{load_info_panel, set_favorite_local, write_exif_local, PhotoInfoPanel};
#[allow(unused_imports)]
pub use transform::{ViewerTransform, MAX_ZOOM, MIN_ZOOM};
#[allow(unused_imports)]
pub use types::{
    AnnotationCreateBody, AnnotationDto, AnnotationUpdateBody, AnnotationsPageDto, LocalAnnotation,
    PhotoCategoryDto, PhotoDetailDto, ThumbPresignDto, MAX_ANNOTATION_BODY_BYTES,
    THUMB_TTL_SECONDS,
};

#[path = "viewer/tests.rs"]
#[cfg(test)]
mod tests;

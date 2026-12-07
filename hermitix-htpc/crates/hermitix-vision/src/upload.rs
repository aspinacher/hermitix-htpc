//! upload（M4-c，vision-upload-worker 施工）：上传队列=进度/暂停/失败重试/断点续传。
//! 页面 vision.upload｜功能点 VIS-36/03｜契约锚点 upload POST=raw octet-stream body+
//! query filename（必填）/galleryId?，回 Photo 实体 200，上限 50MB、sha256 同图库幂等去重（服务端）。
//! 队列持久化=vision_uploads 五态（queued/uploading/done/failed/canceled）+attempts+last_error，
//! 崩溃/重启可恢复（id 本域 UUID 客户端生成）；file_path 为 §9 敏感列禁入日志/遥测。
//! HEIC/HEIF 原图上传后经 heic 模块转码 JPEG 登记 thumb-source（photo/{photoId}/thumb-source）。
//!
//! 契约锚点（事实来源=docs/需求文档/领域细分/图片领域/契约盘点.md §3 实测行）：
//! - `POST /api/vision/upload`：**raw octet-stream body + query filename（必填）/
//!   galleryId?**（04 §4.2 multipart 记载作废）；上限 50MB、扩展名白名单 9 种、
//!   sha256 同图库幂等去重（VIS-03，服务端）；回 Photo 实体 200。
//! - `POST /api/vision/photo/{photoId}/thumb-source`：body=转换后 JPEG 字节裸体
//!   （服务端 FFD8 头校验；换键回收旧对象防孤儿）；回 Photo 实体 200（VC-17）。
//! - 白名单/上限与服务端 VisionUploadService.IMAGE_EXT / VisionConfig.uploadMaxBytes
//!   （默认 52428800）逐字对齐；扩展名归一 toLowerCase（jpeg/jpg 双收）。
//!
//! 断点续传口径（禁臆造）：服务端**无 Range 断点上传端点**——本域「续传」=
//! attempts 递增的**整文件重传**，由服务端 sha256 同图库幂等去重兜底防重复入库。
//! 崩溃恢复=启动时扫 queued/failed 行（limit 截断），终态 done/canceled 出队清扫。
//!
//! 【缺口上报 team-lead，禁私改 db/client 冻结构】：
//! ① photo_ref 回写无仓储函数：db::uploads 仅 enqueue(None)/transition/mark_attempt/
//!   remove，无 update_photo_ref——上传成功后 photo 留痕由调用方另行处理（本模块不留痕）；
//! ② db 行 SELECT（get_upload/list_by_status）刻意不含 file_path（§9 敏感列不外泄），
//!   亦无 gallery_id 列——两者由会话内 `UploadSession` 内存登记补偿，跨进程重启后
//!   由调用方（UI 拖拽/选择上下文）重新 remember 后再恢复；
//! ③ 服务端无 Range 断点端点（见上「断点续传口径」）。

pub mod engine;
pub mod types;

pub use engine::{
    is_heic_format, RecoveryReport, RunnerControl, ThumbSourceOutcome, UploadOutcome,
    UploadProgress, UploadSession,
};
pub use types::{
    LocalReject, PhotoDto, UploadStatus, UploadTask, MAX_RETRY_AFTER_SECS, MAX_UPLOAD_ATTEMPTS,
    MAX_UPLOAD_BYTES, RECOVER_SCAN_LIMIT, RETRY_BASE_MS, RETRY_MAX_MS, UPLOAD_EXT_WHITELIST,
};

#[path = "upload/tests.rs"]
#[cfg(test)]
mod tests;

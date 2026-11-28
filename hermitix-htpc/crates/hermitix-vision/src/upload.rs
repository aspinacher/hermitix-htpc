//! upload（M4-c，vision-upload-worker 施工）：上传队列=进度/暂停/失败重试/断点续传。
//! 页面 vision.upload｜功能点 VIS-36/03｜契约锚点 upload POST=raw octet-stream body+
//! query filename（必填）/galleryId?，回 Photo 实体 200，上限 50MB、sha256 同图库幂等去重（服务端）。
//! 队列持久化=vision_uploads 五态（queued/uploading/done/failed/canceled）+attempts+last_error，
//! 崩溃/重启可恢复（id 本域 UUID 客户端生成）；file_path 为 §9 敏感列禁入日志/遥测。
//! HEIC/HEIF 原图上传后经 heic 模块转码 JPEG 登记 thumb-source（photo/{photoId}/thumb-source）。

-- V8__album_storage.sql（第233轮·批G）：相册绑定对象存储配置。
-- storage_profile_id 可空=用 vision 域默认（storage-plugin resolve）；storage_prefix 可空=默认 album/<id>/。
-- 引用的是 storage-plugin 的 storage_profile 表（同库）；不加外键约束（插件独立演进，删配置由服务层拦）。
ALTER TABLE vision_album ADD COLUMN storage_profile_id VARCHAR(36) NULL;
ALTER TABLE vision_album ADD COLUMN storage_prefix VARCHAR(255) NULL;
CREATE INDEX idx_vision_album_storage ON vision_album (storage_profile_id);

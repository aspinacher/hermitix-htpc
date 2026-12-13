-- V10__library_storage.sql（第234轮·批H）：媒体库绑定对象存储配置。
-- storage_profile_id 可空=用 media 域默认；storage_path 已有（库内对象前缀），此处只加「用哪个存储」。
ALTER TABLE media_library ADD COLUMN storage_profile_id VARCHAR(36) NULL;
CREATE INDEX idx_media_library_storage ON media_library (storage_profile_id);

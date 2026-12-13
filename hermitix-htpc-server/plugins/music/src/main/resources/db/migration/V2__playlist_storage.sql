-- V2__playlist_storage.sql（第235轮·批H）：歌单绑定对象存储配置。
-- storage_profile_id 可空=用 music 域默认；storage_prefix 可空=默认 playlist/<id>/。
ALTER TABLE music_playlist ADD COLUMN storage_profile_id VARCHAR(36) NULL;
ALTER TABLE music_playlist ADD COLUMN storage_prefix VARCHAR(255) NULL;
CREATE INDEX idx_music_playlist_storage ON music_playlist (storage_profile_id);

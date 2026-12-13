-- V2__deck_storage.sql（第234轮·批H）：卡组绑定对象存储配置（与 vision 相册/media 库同款）。
-- storage_profile_id 可空=用 learn 域默认；storage_prefix 可空=默认 deck/<id>/。
ALTER TABLE learn_deck ADD COLUMN storage_profile_id VARCHAR(36) NULL;
ALTER TABLE learn_deck ADD COLUMN storage_prefix VARCHAR(255) NULL;
CREATE INDEX idx_learn_deck_storage ON learn_deck (storage_profile_id);

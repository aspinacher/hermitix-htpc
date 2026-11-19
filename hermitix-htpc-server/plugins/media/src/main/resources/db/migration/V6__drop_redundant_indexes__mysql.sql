-- V6（MySQL8 变体）：清理被 V3 唯一键完全覆盖的 V2 冗余普通索引（来源：旧 V6 原样迁入）
-- 依据：uk_media_item_object_key(object_key) 完全覆盖 idx_media_item_object_key，
--       uk_playback_user_item(user_id, item_id) 完全覆盖 idx_playback_user_item。
-- H2 变体见同目录 V6__drop_redundant_indexes__h2.sql（DROP INDEX 语法按库分形）。
ALTER TABLE media_item DROP INDEX idx_media_item_object_key;
ALTER TABLE playback_record DROP INDEX idx_playback_user_item;

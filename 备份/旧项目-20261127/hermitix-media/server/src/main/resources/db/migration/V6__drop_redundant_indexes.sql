-- V6：清理被 V3 唯一键完全覆盖的 V2 冗余普通索引（核对报告 §8.4 识别）
-- 依据：uk_media_item_object_key(object_key) 完全覆盖 idx_media_item_object_key，
--       uk_playback_user_item(user_id, item_id) 完全覆盖 idx_playback_user_item，
--       相关读取均可走唯一键；执行前四步门证据见 媒体文档/任务规划/后续方案.md §四。
ALTER TABLE media_item DROP INDEX idx_media_item_object_key;
ALTER TABLE playback_record DROP INDEX idx_playback_user_item;

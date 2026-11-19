-- 媒体归属分类（自定义分类树的最小落地：一个媒体条目归属一个分类）
ALTER TABLE media_item ADD COLUMN category_id VARCHAR(36) NULL;

CREATE INDEX idx_media_item_category ON media_item (category_id);

-- 对象键唯一：扫描与人工登记都以 object_key 判重，避免脏数据
ALTER TABLE media_item ADD CONSTRAINT uk_media_item_object_key UNIQUE (object_key);

-- 播放记录按用户 + 条目唯一，保证续播位置只更新不重复插入
ALTER TABLE playback_record ADD CONSTRAINT uk_playback_user_item UNIQUE (user_id, item_id);

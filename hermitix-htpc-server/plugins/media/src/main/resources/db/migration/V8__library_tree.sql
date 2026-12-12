-- V8：媒体库多级树（第 160 轮·IA 要求「每个域都支持多级分类」video 域）
-- parent_id 为空 = 根库；库无 update/delete 端点（不可变）→ 无需防环/删守卫。
ALTER TABLE media_library ADD COLUMN parent_id VARCHAR(36) NULL;
CREATE INDEX idx_mlib_parent ON media_library (parent_id);

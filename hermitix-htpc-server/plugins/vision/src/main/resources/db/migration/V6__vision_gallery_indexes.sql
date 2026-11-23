-- vision-plugin v2.2（自审轮 215）：gallery_id 索引补齐
-- V4 以 ALTER 加列（gallery_id/content_hash）但未建索引——时间线首筛 gallery_id 全表扫，
-- 上传去重（gallery_id+content_hash）同样全表扫；照片量增长后库加载线性劣化。
-- H2（MODE=MySQL）兼容：标准 CREATE INDEX 语句。

CREATE INDEX idx_vision_photo_gallery ON vision_photo (gallery_id);
CREATE INDEX idx_vision_photo_gallery_taken ON vision_photo (gallery_id, taken_at);
CREATE INDEX idx_vision_photo_gallery_hash ON vision_photo (gallery_id, content_hash);

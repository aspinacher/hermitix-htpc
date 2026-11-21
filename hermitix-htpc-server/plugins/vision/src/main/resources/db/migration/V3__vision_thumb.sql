-- vision-plugin v1 缩略图（VI-10，hermitix-vision/docs/02）：压缩版对象 key 落库
-- thumb 端点优先返回 thumb_key（≤512px jpg），无则回退原图（v1 行为）
CREATE INDEX idx_vision_photo_created ON vision_photo (created_at);
ALTER TABLE vision_photo ADD COLUMN thumb_key VARCHAR(500) NULL;

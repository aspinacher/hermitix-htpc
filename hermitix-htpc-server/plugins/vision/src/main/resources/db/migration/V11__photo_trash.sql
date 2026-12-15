-- V11__photo_trash.sql（VIS-35 回收站与恢复，M3；FM-VIS-35/G5）：
-- 照片软删两列：deleted_at=软删起点（NULL=未删），purge_after=到期清理时点（=deleted_at+30 天）。
-- 口径：30 天为唯一保留期、不提供配置（05-F4 vision.trash / 01-R4b FM-VIS-35）；
-- 还原回原时间线位置（含分类/标签/相册不脱链）→ 软删只翻列，不删对象/不删关联行（D-VIS-01 处置）。
-- 双兼容同 V3/V4：ALTER ADD COLUMN 无默认值回填（存量行自动 NULL=未删）、标准 CREATE INDEX。
ALTER TABLE vision_photo ADD COLUMN deleted_at TIMESTAMP NULL;
ALTER TABLE vision_photo ADD COLUMN purge_after TIMESTAMP NULL;
CREATE INDEX idx_vision_photo_deleted ON vision_photo (deleted_at);
CREATE INDEX idx_vision_photo_purge ON vision_photo (purge_after);

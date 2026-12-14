-- V10：分类归属相册（第249轮·用户 IA 口径：「相册是一级目录，分类是相册内的二级、三级目录」）
-- 在此之前 vision_category 的归属维度是 gallery_id（v2 概念）与 parent_id（V7 多级树），
-- 与 UI 的「相册」（vision_album）不是一回事，导致侧栏只能展示两组并列、说不清层级关系。
-- 本迁移给分类补 album_id（可空=历史未归属数据，回退到按 user 全量展示，不丢数据）。
ALTER TABLE vision_category ADD COLUMN album_id VARCHAR(36) NULL;
CREATE INDEX idx_vcat_album ON vision_category (album_id);

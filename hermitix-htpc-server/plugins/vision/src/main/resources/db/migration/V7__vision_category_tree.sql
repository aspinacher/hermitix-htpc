-- V7：分类多级树（第 156 轮·用户 IA 要求「每个域都支持多级分类」第一域）
-- parent_id 为空 = 根分类；自引用外链式树（禁取代原平面列表语义，旧行全部视为根节点）。
ALTER TABLE vision_category ADD COLUMN parent_id VARCHAR(36) NULL;
CREATE INDEX idx_vcat_parent ON vision_category (parent_id);

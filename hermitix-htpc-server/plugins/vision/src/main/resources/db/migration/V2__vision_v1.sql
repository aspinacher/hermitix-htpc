-- vision-plugin v1 扩展（hermitix-vision/docs/02：VI-5 分类 / VI-6 批注 / VI-9 筛选）
-- 分类=属性标记（多对多），相册=整理视图（V1 已有），两套语义并存
-- 批注=W3C Web Annotation 简化模型：body + 可选归一化区域（0..1，全空=整图批注）
-- 双兼容约束同 V1：无 ENGINE/CHARSET 子句、VARCHAR(36) 主键、TIMESTAMP NULL

CREATE TABLE vision_category (
    id         VARCHAR(36)  NOT NULL,
    user_id    VARCHAR(64)  NOT NULL DEFAULT 'local',
    name       VARCHAR(255) NOT NULL,
    color      VARCHAR(16)  NULL,
    sort       INT          NULL,
    created_at TIMESTAMP    NULL,
    PRIMARY KEY (id)
);

CREATE TABLE vision_photo_category (
    id          VARCHAR(36) NOT NULL,
    photo_id    VARCHAR(36) NOT NULL,
    category_id VARCHAR(36) NOT NULL,
    created_at  TIMESTAMP   NULL,
    PRIMARY KEY (id)
);
CREATE UNIQUE INDEX uk_vision_photo_category ON vision_photo_category (photo_id, category_id);
CREATE INDEX idx_vpc_category ON vision_photo_category (category_id);

CREATE TABLE vision_annotation (
    id         VARCHAR(36) NOT NULL,
    photo_id   VARCHAR(36) NOT NULL,
    user_id    VARCHAR(64) NOT NULL DEFAULT 'local',
    body       TEXT        NOT NULL,
    region_x   FLOAT       NULL,
    region_y   FLOAT       NULL,
    region_w   FLOAT       NULL,
    region_h   FLOAT       NULL,
    created_at TIMESTAMP   NULL,
    updated_at TIMESTAMP   NULL,
    PRIMARY KEY (id)
);
CREATE INDEX idx_vision_anno_photo ON vision_annotation (photo_id);

-- vision-plugin v2 标签（hermitix-vision/docs/04 图库与标签设计）：
-- 标签=图库私有、自由命名（无颜色/快捷键，区别于分类）；照片与标签多对多（一图多标签）。
-- 双兼容约束同前：无 ENGINE/CHARSET 子句、VARCHAR(36) 主键、TIMESTAMP NULL。

CREATE TABLE vision_tag (
    id         VARCHAR(36)  NOT NULL,
    gallery_id VARCHAR(36)  NOT NULL,
    name       VARCHAR(64)  NOT NULL,
    created_at TIMESTAMP    NULL,
    PRIMARY KEY (id)
);
CREATE UNIQUE INDEX uk_vision_tag ON vision_tag (gallery_id, name);

CREATE TABLE vision_photo_tag (
    photo_id   VARCHAR(36) NOT NULL,
    tag_id     VARCHAR(36) NOT NULL,
    created_at TIMESTAMP   NULL,
    PRIMARY KEY (photo_id, tag_id)
);
CREATE INDEX idx_vpt_tag ON vision_photo_tag (tag_id);

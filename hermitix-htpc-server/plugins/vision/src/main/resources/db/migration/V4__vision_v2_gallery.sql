-- vision-plugin v2（hermitix-vision/docs/04 图库与标签设计 v2.1）：
-- 图库=权限容器+父文件夹（物理联动）；成员表按用户隔离（非成员不可见）；
-- 照片归属图库并带 content_hash（sha256，移动保关联）；分类改图库私有。
-- 回填：按既有 user_id 建默认图库（prefix=存储根 photos/），photo/category 回填 gallery_id。

CREATE TABLE vision_gallery (
    id         VARCHAR(36)  NOT NULL,
    owner_id   VARCHAR(64)  NOT NULL,
    name       VARCHAR(255) NOT NULL,
    prefix     VARCHAR(500) NOT NULL,
    created_at TIMESTAMP    NULL,
    PRIMARY KEY (id)
);
CREATE INDEX idx_vg_owner ON vision_gallery (owner_id);

CREATE TABLE vision_gallery_member (
    gallery_id VARCHAR(36) NOT NULL,
    user_id    VARCHAR(64) NOT NULL,
    role       VARCHAR(16) NOT NULL,
    PRIMARY KEY (gallery_id, user_id)
);
CREATE INDEX idx_vgm_user ON vision_gallery_member (user_id);

ALTER TABLE vision_photo    ADD COLUMN gallery_id   VARCHAR(36) NULL;
ALTER TABLE vision_photo    ADD COLUMN content_hash CHAR(64)    NULL;
ALTER TABLE vision_category ADD COLUMN gallery_id   VARCHAR(36) NULL;

INSERT INTO vision_gallery (id, owner_id, name, prefix, created_at)
SELECT REPLACE(UUID(), '-', ''), u.user_id, '默认图库', 'photos/', CURRENT_TIMESTAMP
FROM (SELECT DISTINCT user_id FROM vision_photo
      UNION
      SELECT DISTINCT user_id FROM vision_category) u;

INSERT INTO vision_gallery_member (gallery_id, user_id, role)
SELECT g.id, g.owner_id, 'owner' FROM vision_gallery g;

UPDATE vision_photo
SET gallery_id = (SELECT g.id FROM vision_gallery g
                  WHERE g.owner_id = vision_photo.user_id AND g.prefix = 'photos/'
                  ORDER BY g.created_at LIMIT 1)
WHERE gallery_id IS NULL;

UPDATE vision_category
SET gallery_id = (SELECT g.id FROM vision_gallery g
                  WHERE g.owner_id = vision_category.user_id AND g.prefix = 'photos/'
                  ORDER BY g.created_at LIMIT 1)
WHERE gallery_id IS NULL;

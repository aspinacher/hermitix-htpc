-- V3（第 184 轮·IA 各域多级分类）：docs 标签实体化+多级树。
-- 旧 docs_doc_tag（doc_id, tag 字符串）保持不动保读兼容；新链路走 docs_tag 实体 + docs_doc_tag_ref。
-- 数据迁移：把已用标签字符串提升为实体（user_id=local 归属既有属主口径），再把引用复制到新表。
CREATE TABLE docs_tag (
    id         VARCHAR(36)  NOT NULL,
    user_id    VARCHAR(64)  NOT NULL DEFAULT 'local',
    name       VARCHAR(64)  NOT NULL,
    parent_id  VARCHAR(36)  NULL,
    created_at TIMESTAMP    NULL,
    PRIMARY KEY (id)
);
CREATE INDEX idx_docs_tag_parent ON docs_tag (parent_id);
CREATE UNIQUE INDEX uk_docs_tag_user_name ON docs_tag (user_id, name);

CREATE TABLE docs_doc_tag_ref (
    id     VARCHAR(36) NOT NULL,
    doc_id VARCHAR(36) NOT NULL,
    tag_id VARCHAR(36) NOT NULL,
    PRIMARY KEY (id)
);
CREATE UNIQUE INDEX uk_docs_doc_tag_ref ON docs_doc_tag_ref (doc_id, tag_id);
CREATE INDEX idx_docs_dtr_tag ON docs_doc_tag_ref (tag_id);

-- 数据迁移（幂等思路：按需手工核验；H2/MySQL 双兼容语法）
INSERT INTO docs_tag (id, user_id, name, parent_id, created_at)
SELECT UUID(), 'local', t.tag, NULL, NOW()
FROM (SELECT DISTINCT tag FROM docs_doc_tag) t;

INSERT INTO docs_doc_tag_ref (id, doc_id, tag_id)
SELECT UUID(), d.doc_id, tg.id
FROM docs_doc_tag d
JOIN docs_tag tg ON tg.name = d.tag AND tg.user_id = 'local'
WHERE NOT EXISTS (
    SELECT 1 FROM docs_doc_tag_ref r WHERE r.doc_id = d.doc_id AND r.tag_id = tg.id
);

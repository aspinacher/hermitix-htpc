-- docs-plugin schema（M5，docs/05 主功能扩展方案）
-- MySQL8 与 H2（MODE=MySQL）双兼容；v1 全文检索用 LIKE（数据量小；ngram FULLTEXT 后续排期——H2 无对应语法）

CREATE TABLE docs_document (
    id           VARCHAR(36)  NOT NULL,
    user_id      VARCHAR(64)  NOT NULL DEFAULT 'local',
    title        VARCHAR(255) NOT NULL,
    format       VARCHAR(16)  NOT NULL,
    object_key   VARCHAR(500) NOT NULL,
    file_size    BIGINT       NULL,
    content_text MEDIUMTEXT   NULL,
    created_at   TIMESTAMP    NULL,
    PRIMARY KEY (id)
);
CREATE INDEX idx_docs_title ON docs_document (title);

CREATE TABLE docs_doc_tag (
    id      VARCHAR(36)  NOT NULL,
    doc_id  VARCHAR(36)  NOT NULL,
    tag     VARCHAR(64)  NOT NULL,
    PRIMARY KEY (id)
);
CREATE UNIQUE INDEX uk_docs_tag ON docs_doc_tag (doc_id, tag);
CREATE INDEX idx_docs_tag_tag ON docs_doc_tag (tag);

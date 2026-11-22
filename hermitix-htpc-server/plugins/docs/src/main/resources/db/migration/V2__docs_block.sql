-- docs-plugin V2：块式文档表（docs/10 块式文档编辑器方案，V-D1 服务端半，BD-1）
-- MySQL8 与 H2（MODE=MySQL）双兼容；blocks_json 存编辑器块结构 JSON（原样存取），
-- content_text 为服务端从 blocks 提取的纯文本（供全文检索 LIKE）；version 乐观锁（冲突→409）

CREATE TABLE docs_block_doc (
    id           VARCHAR(36)  NOT NULL,
    user_id      VARCHAR(64)  NOT NULL,
    title        VARCHAR(255) NOT NULL,
    blocks_json  LONGTEXT     NOT NULL,
    content_text MEDIUMTEXT   NULL,
    created_at   TIMESTAMP    NULL,
    updated_at   TIMESTAMP    NULL,
    version      BIGINT       NOT NULL DEFAULT 1,
    PRIMARY KEY (id)
);
CREATE INDEX idx_docs_block_user ON docs_block_doc (user_id, updated_at);

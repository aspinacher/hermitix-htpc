-- V6__docs_annotation.sql（OFF-14 批注；架构卷3 §O5.4 契约草案落地，第265轮 OFF P1 批）
-- MySQL8 与 H2（MODE=MySQL）双兼容；anchor/body 以 MEDIUMTEXT 存 JSON 原样（同 blocks_json 存法，裁决 O-3）。
-- 与草案差异登记：增 deleted_at 列（路由草案 DELETE=软删+到期物理清，草案 DDL 缺列）；
-- 到期清理按 deleted_at+保留期（docs.trash.retention-days，默认 30 天）计算，不另设 purge_after 列；
-- 草案 60 天物理清数字与 PM Q-OFF-1（服务端待确认）冲突 → 已回报主会话待终裁，保留期可配置。
CREATE TABLE docs_annotation (
    id           VARCHAR(36)  NOT NULL,
    user_id      VARCHAR(64)  NOT NULL,
    doc_id       VARCHAR(36)  NULL,        -- 只读文档（docs_document）
    block_doc_id VARCHAR(36)  NULL,        -- 块文档（docs_block_doc）
    anchor_kind  VARCHAR(16)  NOT NULL,    -- block/pdf_page/cfi/epub_cfi/range/form_field（卷3 草案4值 ∪ 卷2 客户端5值）
    anchor       MEDIUMTEXT   NOT NULL,    -- 锚点 JSON 原样（对象；规范串入库）
    body         MEDIUMTEXT   NULL,
    color        VARCHAR(16)  NULL,
    resolved     TINYINT      NOT NULL DEFAULT 0,
    created_at   TIMESTAMP    NULL,
    updated_at   TIMESTAMP    NULL,
    deleted_at   TIMESTAMP    NULL,
    rev          BIGINT       NOT NULL DEFAULT 1,
    PRIMARY KEY (id)
);
CREATE INDEX idx_docs_annotation_user ON docs_annotation (user_id, updated_at);
CREATE INDEX idx_docs_annotation_doc ON docs_annotation (doc_id, updated_at);
CREATE INDEX idx_docs_annotation_block ON docs_annotation (block_doc_id, updated_at);
CREATE INDEX idx_docs_annotation_deleted ON docs_annotation (deleted_at);

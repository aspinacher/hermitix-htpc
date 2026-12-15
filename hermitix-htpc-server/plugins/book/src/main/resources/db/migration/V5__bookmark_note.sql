-- V5__bookmark_note.sql（BOO-04 阅读进度/书签/笔记——书签与笔记半；T-BOO-04 planned 端点族服务端实现）
-- MySQL8 与 H2（MODE=MySQL）双兼容：无 ENGINE/CHARSET 子句、VARCHAR(36) 主键、
-- TIMESTAMP NULL、无外键约束（归属校验在端点层，与 V1 一致；写法同 media V12/vision V11 通例）。
-- position=不透明串（EPUB=CFI、PDF=页码；BOO-G03 无语义标定→原样存取，与 book_progress.position 同口径）。
-- 幂等：同 user×book×position 书签唯一（uk_book_bookmark_pos）；笔记允许同位置多条（同页多摘要是合法场景，无唯一约束）。

CREATE TABLE book_bookmark (
    id         VARCHAR(36)  NOT NULL,
    user_id    VARCHAR(64)  NOT NULL,
    book_id    VARCHAR(36)  NOT NULL,
    position   VARCHAR(500) NOT NULL,
    label      VARCHAR(255) NULL,
    created_at TIMESTAMP    NULL,
    PRIMARY KEY (id)
);
CREATE UNIQUE INDEX uk_book_bookmark_pos ON book_bookmark (user_id, book_id, position);
CREATE INDEX idx_book_bookmark_book ON book_bookmark (book_id);

CREATE TABLE book_note (
    id         VARCHAR(36)   NOT NULL,
    user_id    VARCHAR(64)   NOT NULL,
    book_id    VARCHAR(36)   NOT NULL,
    position   VARCHAR(500)  NOT NULL,
    text       VARCHAR(10240) NOT NULL,
    created_at TIMESTAMP     NULL,
    updated_at TIMESTAMP     NULL,
    PRIMARY KEY (id)
);
CREATE INDEX idx_book_note_book ON book_note (book_id);

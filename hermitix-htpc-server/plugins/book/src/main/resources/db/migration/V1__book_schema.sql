-- book-plugin schema（M3，docs/05 主功能扩展方案）
-- MySQL8 与 H2（MODE=MySQL）双兼容

CREATE TABLE book (
    id         VARCHAR(36)  NOT NULL,
    user_id    VARCHAR(64)  NOT NULL DEFAULT 'local',
    title      VARCHAR(255) NOT NULL,
    author     VARCHAR(255) NULL,
    format     VARCHAR(16)  NOT NULL,
    object_key VARCHAR(500) NOT NULL,
    file_size  BIGINT       NULL,
    created_at TIMESTAMP    NULL,
    PRIMARY KEY (id)
);
CREATE UNIQUE INDEX uk_book_key ON book (object_key);
CREATE INDEX idx_book_title ON book (title);

CREATE TABLE book_progress (
    id         VARCHAR(36)  NOT NULL,
    user_id    VARCHAR(64)  NOT NULL,
    book_id    VARCHAR(36)  NOT NULL,
    position   VARCHAR(500) NULL,
    percent    INT          NULL,
    updated_at TIMESTAMP    NULL,
    PRIMARY KEY (id)
);
CREATE UNIQUE INDEX uk_book_progress ON book_progress (user_id, book_id);

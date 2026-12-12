-- V2（第 187 轮·IA 各域多级分类）：书籍多级分类。
-- book 域此前无任何分组概念；本迁移建分类实体+书籍关联（不动 book 主表）。
-- MySQL8 与 H2（MODE=MySQL）双兼容。
CREATE TABLE book_category (
    id         VARCHAR(36)  NOT NULL,
    user_id    VARCHAR(64)  NOT NULL DEFAULT 'local',
    name       VARCHAR(128) NOT NULL,
    parent_id  VARCHAR(36)  NULL,
    created_at TIMESTAMP    NULL,
    PRIMARY KEY (id)
);
CREATE INDEX idx_bcat_parent ON book_category (parent_id);
CREATE UNIQUE INDEX uk_bcat_user_name ON book_category (user_id, name);

CREATE TABLE book_book_category (
    id          VARCHAR(36) NOT NULL,
    book_id     VARCHAR(36) NOT NULL,
    category_id VARCHAR(36) NOT NULL,
    PRIMARY KEY (id)
);
CREATE UNIQUE INDEX uk_bbcat ON book_book_category (book_id, category_id);
CREATE INDEX idx_bbcat_cat ON book_book_category (category_id);

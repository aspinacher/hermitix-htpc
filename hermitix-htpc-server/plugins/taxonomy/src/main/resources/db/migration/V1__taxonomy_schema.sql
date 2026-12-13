-- taxonomy-plugin（可配置分类体系设计 2026-12-13）：
-- 属性维度=分类方式（曲风/语言/年代…，可配置增删）；维度内多级值树；条目↔维度值多对多。
-- 与「存储位置」型多级分类严格分野：本表体系零物理影响。双兼容约束同族：无 ENGINE/CHARSET、VARCHAR(36) 主键、TIMESTAMP NULL。
CREATE TABLE tax_dimension (
    id         VARCHAR(36)  NOT NULL,
    domain     VARCHAR(32)  NOT NULL,
    user_id    VARCHAR(64)  NOT NULL,
    name       VARCHAR(255) NOT NULL,
    sort       INT          NULL,
    created_at TIMESTAMP    NULL,
    PRIMARY KEY (id)
);
CREATE UNIQUE INDEX uk_tax_dimension ON tax_dimension (domain, user_id, name);

CREATE TABLE tax_node (
    id           VARCHAR(36)  NOT NULL,
    dimension_id VARCHAR(36)  NOT NULL,
    parent_id    VARCHAR(36)  NULL,
    name         VARCHAR(255) NOT NULL,
    sort         INT          NULL,
    created_at   TIMESTAMP    NULL,
    PRIMARY KEY (id)
);
CREATE INDEX idx_tax_node_dim ON tax_node (dimension_id);

CREATE TABLE tax_link (
    id         VARCHAR(36) NOT NULL,
    domain     VARCHAR(32) NOT NULL,
    item_id    VARCHAR(64) NOT NULL,
    node_id    VARCHAR(36) NOT NULL,
    created_at TIMESTAMP   NULL,
    PRIMARY KEY (id)
);
CREATE UNIQUE INDEX uk_tax_link ON tax_link (item_id, node_id);
CREATE INDEX idx_tax_link_node ON tax_link (node_id);

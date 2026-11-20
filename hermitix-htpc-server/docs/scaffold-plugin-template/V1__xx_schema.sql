-- <域>plugin schema（从 docs/scaffold-plugin-template 复制，改 <域> 为实际域名）
-- MySQL8 与 H2（MODE=MySQL）双兼容：无 ENGINE/CHARSET 子句、VARCHAR(36) 主键、TIMESTAMP NULL

CREATE TABLE <域>_item (
    id         VARCHAR(36)  NOT NULL,
    user_id    VARCHAR(64)  NOT NULL DEFAULT 'local',
    name       VARCHAR(255) NOT NULL,
    created_at TIMESTAMP    NULL,
    PRIMARY KEY (id)
);

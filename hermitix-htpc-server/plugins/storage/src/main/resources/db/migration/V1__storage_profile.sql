-- V1__storage_profile.sql（第232轮）：平台级对象存储配置。
-- scope: global=全局默认；domain:<pluginId>=域级（如 domain:vision）。
-- 唯一性「每个 scope 至多一个 global」在服务层校验（MySQL 无过滤索引，H2 同）。
-- 凭据只写不回显（管理 API 脱敏）；storage-plugin 统一构建 S3 客户端供各域使用。
CREATE TABLE storage_profile (
    id               VARCHAR(36)  NOT NULL,
    name             VARCHAR(64)  NOT NULL,
    scope            VARCHAR(80)  NOT NULL,
    endpoint         VARCHAR(255) NOT NULL,
    public_endpoint  VARCHAR(255) NULL,
    region           VARCHAR(64)  NULL,
    bucket           VARCHAR(255) NOT NULL,
    access_key       VARCHAR(255) NULL,
    secret_key       VARCHAR(255) NULL,
    path_style       BOOLEAN      NOT NULL DEFAULT TRUE,
    enabled          BOOLEAN      NOT NULL DEFAULT TRUE,
    created_by       VARCHAR(64)  NULL,
    created_at       TIMESTAMP    NULL,
    updated_at       TIMESTAMP    NULL,
    PRIMARY KEY (id)
);
CREATE UNIQUE INDEX uk_storage_profile_scope_name ON storage_profile (scope, name);
CREATE INDEX idx_storage_profile_scope ON storage_profile (scope);

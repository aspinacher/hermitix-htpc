-- V4__storage_profile_local_type.sql（第292轮·用户裁决「新增 LOCAL 类型：服务器本地磁盘目录绑定」）。
-- MySQL8 与 H2（MODE=MySQL）双兼容：单语句 ALTER、无 IF NOT EXISTS（Flyway 保证一次性执行；
-- MySQL 8 不支持 ADD COLUMN IF NOT EXISTS），写法对齐 storage V1~V3 与 book V6 通例。
-- H2 2.3.232 MODE=MySQL 实测：ADD COLUMN DEFAULT / MODIFY COLUMN 置 NULL 均可执行（2026-12-18 探针）。
-- type：S3（默认=既有行为，存量行回填 S3）| LOCAL（服务器本地磁盘目录绑定，local_path 必填）。
-- endpoint/bucket 放宽为可空：LOCAL 配置无 S3 端点/桶（服务层校验保证 LOCAL→local_path 必填、
-- S3→endpoint/bucket 必填，见 StorageProfiles.save）；V1 的 NOT NULL 约束仅服务 S3 时代，一并放宽。
-- 重放安全：Flyway history（flyway_schema_history_storage）保证一次性执行；重复 migrate 应用 0 条。

ALTER TABLE storage_profile ADD COLUMN type VARCHAR(8) NOT NULL DEFAULT 'S3';
ALTER TABLE storage_profile ADD COLUMN local_path VARCHAR(512) NULL;
ALTER TABLE storage_profile MODIFY COLUMN endpoint VARCHAR(255) NULL;
ALTER TABLE storage_profile MODIFY COLUMN bucket VARCHAR(255) NULL;
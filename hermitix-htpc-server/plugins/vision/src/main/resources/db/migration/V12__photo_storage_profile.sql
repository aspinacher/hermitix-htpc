-- V12__photo_storage_profile.sql（第294轮·vision I/O 绑定路由批）：照片行记录写入时有效存储位置。
-- 语义（裁决口径·披露在案）：相册存储绑定只决定**新写入**目标；上传时把相册绑定值写入本行；
-- 读取/删除/移动/回收按行内 profile 解析；NULL=vision 全局默认（现行为不变）。
-- 已存照片不迁移：相册改绑不影响旧照片（旧行保持写入时 profile，语义披露）。
-- 双兼容同 V8/V11 通例：单语句 ALTER ADD COLUMN 可空、无默认值回填（存量行自动 NULL）、
-- MySQL 8 不支持 ADD COLUMN IF NOT EXISTS 故不用；Flyway history（flyway_schema_history_vision_plugin）
-- 保证一次性执行，重复 migrate 应用 0 条（H2 MODE=MySQL 与 storage V4 同写法口径）。
-- 引用 storage-plugin storage_profile.id（同库，VARCHAR(36) 对齐 V8 相册绑定列）；不加外键（插件独立演进）。
ALTER TABLE vision_photo ADD COLUMN storage_profile_id VARCHAR(36) NULL;

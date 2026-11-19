-- T4 标签多端同步（策略 B）：sync_journal 增加 payload 列
-- 存量协议缺陷修复：增量 pull 此前 payload 恒为 {}，所有实体的 upsert 内容都无法带回
-- 注意：tags/game_tags 表 V1 已建、deleted 列 V2 已补，本迁移不建表
ALTER TABLE sync_journal ADD COLUMN payload JSON NULL;
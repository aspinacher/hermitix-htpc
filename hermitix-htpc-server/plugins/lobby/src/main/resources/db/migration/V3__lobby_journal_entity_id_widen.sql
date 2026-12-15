-- ===== V3__lobby_journal_entity_id_widen.sql =====
-- V1 把 sync_journal.entity_id 定为 VARCHAR(64)，但 game_tags 复合键 gid:tid 在 UUID 口径下为 73 字符
-- （LobbySyncService.applyGameTag 与游戏域 C8 同源 journal 均按此口径写），MySQL 严格模式/H2 均会截断报错。
-- 列宽变更无 H2+MySQL 通用单语句（H2 仅 ALTER COLUMN、MySQL 仅 MODIFY/CHANGE），故用双方言可移植的
-- 表重建法：建新表（宽列）→ 搬数据 → 删旧表 → 建新索引 → 改名。
-- 前提备案：V1 偏差备案已声明「新 schema 无存量行」；H2 仅测试用（每库新建，重建时表恒空，
-- AUTO_INCREMENT 序数无碰撞风险）；MySQL InnoDB 对显式 id 的 INSERT...SELECT 会自动推进 AUTO_INCREMENT 至 max+1。

CREATE TABLE hermitix_lobby.sync_journal_new (
    id BIGINT NOT NULL AUTO_INCREMENT PRIMARY KEY,
    user_id BIGINT NOT NULL DEFAULT 0,
    entity VARCHAR(64) NOT NULL,
    entity_id VARCHAR(128) NOT NULL,
    op VARCHAR(16) NOT NULL,
    version BIGINT NOT NULL,
    payload JSON NULL,
    updated_at DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6)
);

INSERT INTO hermitix_lobby.sync_journal_new (id, user_id, entity, entity_id, op, version, payload, updated_at)
    SELECT id, user_id, entity, entity_id, op, version, payload, updated_at FROM hermitix_lobby.sync_journal;

DROP TABLE hermitix_lobby.sync_journal;

CREATE INDEX idx_sync_user_cursor ON hermitix_lobby.sync_journal_new(user_id, id);

-- 2026-12-15 修正（dev01 实证）：RENAME 目标必须写限定名——MySQL 把未限定的目标名按【连接默认库】解析
-- （JDBC 默认 hermitix_server），首版因此把表整体搬去了 hermitix_server.sync_journal（H2 保留原 schema
-- 故单测未暴露）。dev01 修复路径：RENAME TABLE 搬回 + 删 V3 历史行 + 重新迁移（见交接记录）。
ALTER TABLE hermitix_lobby.sync_journal_new RENAME TO hermitix_lobby.sync_journal;


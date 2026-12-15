-- V4__deck_share.sql（LRN-17 家庭共享卡组 / G2 契约服务端载体；LRN-16 导入导出为无状态 JSON 无需新表）
-- MySQL8 + H2（MODE=MySQL）双兼容（media V12 / vision V11 同口径）：无 ENGINE/CHARSET 子句、
-- VARCHAR(36) 主键、标准 CREATE UNIQUE INDEX、TIMESTAMP NULL（应用层写入）、无外键约束
-- （归属与共享范围校验全在端点层，与 V1 的 G16 口径一致）。

-- learn_deck_share：卡组共享成员表（G2 共享语义载体；与客户端 deck_member 投影同构，
-- 见 crates/hermitix-learn/migrations/sqlite/0001_init.sql：uk deck_id+user_id、status、role）。
-- 口径：
--   · 指定用户共享（非公开池）：需求场景「共享给孩子/全家」落地为按成员逐行添加，
--     「全家」= 对每个家庭成员各 add 一行（服务端无家庭花名册，花名册归 COM 域/LRN-18）。
--   · 唯一性 (deck_id, user_id)；取消共享=硬 DELETE（收回可见性），重新共享=upsert 复活。
--   · role v1 仅 'viewer'（成员只读卡片内容，不可写、复习归属不变）；editor 预留。
--   · status v1 恒 'active'（removed tombstone 为客户端 LWW 概念，服务端硬删）。
CREATE TABLE learn_deck_share (
    id         VARCHAR(36) NOT NULL,
    deck_id    VARCHAR(36) NOT NULL,
    owner_id   VARCHAR(64) NOT NULL,
    user_id    VARCHAR(64) NOT NULL,
    role       VARCHAR(16) NOT NULL DEFAULT 'viewer',
    status     VARCHAR(16) NOT NULL DEFAULT 'active',
    created_at TIMESTAMP   NULL,
    updated_at TIMESTAMP   NULL,
    PRIMARY KEY (id)
);
CREATE UNIQUE INDEX uk_learn_deck_share ON learn_deck_share (deck_id, user_id);
CREATE INDEX idx_learn_deck_share_user ON learn_deck_share (user_id, status);
CREATE INDEX idx_learn_deck_share_deck ON learn_deck_share (deck_id);

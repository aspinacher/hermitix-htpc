-- V1__notification_schema.sql（COM-05 通知中心；用户端个人通知，行级 user_id 隔离）。
-- 双库口径（设计 §3.1）：CREATE TABLE + 独立 CREATE INDEX（auth V1 / storage V2 / media V1 同式，均有 H2 通过实证）；
-- 不带 schema 前缀（audit 的 hermitix_server. 前缀无 H2 背书，不采）；
-- DATETIME(6) 无 H2 实证 → 用 TIMESTAMP（auth/media 同款；MySQL TIMESTAMP 2038 上限对 90 天保留期窗口无实际影响，登记偏差）。
CREATE TABLE notification (
    id           BIGINT NOT NULL AUTO_INCREMENT PRIMARY KEY,
    user_id      VARCHAR(64)  NOT NULL,
    severity     VARCHAR(16)  NOT NULL,
    category     VARCHAR(32)  NOT NULL,
    event_type   VARCHAR(64)  NOT NULL,
    title        VARCHAR(255) NOT NULL,
    body         VARCHAR(1024) NULL,
    payload_json TEXT         NULL,
    dedup_key    VARCHAR(128) NULL,
    read_at      TIMESTAMP    NULL,
    occurred_at  TIMESTAMP    NOT NULL,
    expires_at   TIMESTAMP    NULL
);
CREATE INDEX idx_notif_user_unread ON notification (user_id, read_at, occurred_at);
CREATE INDEX idx_notif_dedup ON notification (dedup_key, occurred_at);
CREATE INDEX idx_notif_expires ON notification (expires_at);

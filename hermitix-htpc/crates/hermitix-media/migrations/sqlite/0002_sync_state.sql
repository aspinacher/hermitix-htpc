-- sync_state 游标表（范本 lobby 0007，PK 列名对齐 media outbox 口径 entity_type）
-- 硬规则：media 0001_init 已含 attempts/last_error/force_flag/batch_id 全列，
-- 禁对 sync_outbox 写 ALTER（重复 ALTER 报 duplicate column name）。
-- pull 游标只增不回退（MAX 兜底）；full_resync=1 时下一轮以 cursor=0 全量重拉。
CREATE TABLE IF NOT EXISTS sync_state (
    entity_type TEXT PRIMARY KEY NOT NULL,
    cursor INTEGER NOT NULL DEFAULT 0,
    last_pull_at TEXT,
    full_resync INTEGER NOT NULL DEFAULT 0,
    updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);

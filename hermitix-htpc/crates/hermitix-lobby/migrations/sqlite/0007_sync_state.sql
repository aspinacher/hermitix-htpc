-- sync_state 游标表（03 §3.4）：per-entity 分立，cursor 只增不回退；
-- full_resync=1 时全量重拉；替旧 app_settings.sync_cursor 标量游标。
-- sync_outbox 重试预算列（03 §5.1）：attempts 累计 8 次入 dead-letter（pushed=-1 人工处理）。
CREATE TABLE IF NOT EXISTS sync_state (
    entity TEXT PRIMARY KEY NOT NULL,
    cursor INTEGER NOT NULL DEFAULT 0,
    last_pull_at TEXT,
    full_resync INTEGER NOT NULL DEFAULT 0,
    updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);
ALTER TABLE sync_outbox ADD COLUMN attempts INTEGER NOT NULL DEFAULT 0;
ALTER TABLE sync_outbox ADD COLUMN last_error TEXT;

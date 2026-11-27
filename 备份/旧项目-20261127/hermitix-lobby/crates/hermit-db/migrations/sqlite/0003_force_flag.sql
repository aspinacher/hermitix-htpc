-- 冲突中心：outbox 强制覆盖标志
ALTER TABLE sync_outbox ADD COLUMN force_flag INTEGER NOT NULL DEFAULT 0;

-- 播放进度补报队列（⑯轮 · Q-P11）：服务端上报失败时**本地留存待补报**（进度不丢）。
-- 硬规则：**独立表**（禁复用 sync_outbox）——sync_outbox 服务于 /api/sync/push 投影，
-- 而服务端未注册任何 media 进度实体（归档实证：连 media_mark 都无端点）→ 复用会永驻 pending。
-- 主键 media_id：同一条目只留**最新**进度（补报语义=服务端 upsert LWW；禁累积历史行）。
CREATE TABLE IF NOT EXISTS media_playback_outbox (
    media_id          TEXT PRIMARY KEY NOT NULL,
    position_seconds  INTEGER NOT NULL,
    duration_seconds  INTEGER,
    attempts          INTEGER NOT NULL DEFAULT 0,
    last_error        TEXT,
    created_at        TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
    updated_at        TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);

CREATE INDEX IF NOT EXISTS idx_playback_outbox_updated
    ON media_playback_outbox(updated_at);

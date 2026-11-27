-- 同步闭环客户端列与表（ADR-009）
ALTER TABLE games ADD COLUMN deleted INTEGER NOT NULL DEFAULT 0;
ALTER TABLE play_sessions ADD COLUMN deleted INTEGER NOT NULL DEFAULT 0;
ALTER TABLE emulator_profiles ADD COLUMN version INTEGER NOT NULL DEFAULT 1;
ALTER TABLE emulator_profiles ADD COLUMN deleted INTEGER NOT NULL DEFAULT 0;
CREATE TABLE IF NOT EXISTS favorites (
    id TEXT PRIMARY KEY,
    game_id TEXT,
    version INTEGER NOT NULL DEFAULT 1,
    updated_at TEXT,
    deleted INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS tags (
    id TEXT PRIMARY KEY,
    user_id TEXT,
    name TEXT,
    color TEXT,
    version INTEGER NOT NULL DEFAULT 1,
    updated_at TEXT,
    deleted INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS game_tags (
    game_id TEXT NOT NULL,
    tag_id TEXT NOT NULL,
    PRIMARY KEY (game_id, tag_id)
);
CREATE TABLE IF NOT EXISTS sync_conflicts (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    entity TEXT NOT NULL,
    entity_id TEXT NOT NULL,
    payload TEXT,
    created_at TEXT NOT NULL
);

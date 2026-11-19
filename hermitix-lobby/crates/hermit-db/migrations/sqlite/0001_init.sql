-- 客户端本地 schema（§5.2 + §22.5）：路径不是主键，来源+指纹为身份。
CREATE TABLE IF NOT EXISTS games (
    id TEXT PRIMARY KEY,
    title TEXT NOT NULL,
    normalized_title TEXT NOT NULL,
    summary TEXT,
    release_date TEXT,
    cover_url TEXT,
    rating REAL,
    version INTEGER NOT NULL DEFAULT 1,
    updated_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_games_normalized ON games(normalized_title);

CREATE TABLE IF NOT EXISTS game_identities (
    id TEXT PRIMARY KEY,
    game_id TEXT NOT NULL REFERENCES games(id) ON DELETE CASCADE,
    source_type TEXT NOT NULL,
    external_id TEXT NOT NULL,
    confidence REAL,
    version INTEGER NOT NULL DEFAULT 1,
    updated_at TEXT NOT NULL,
    UNIQUE(source_type, external_id)
);

CREATE TABLE IF NOT EXISTS library_sources (
    id TEXT PRIMARY KEY,
    device_id TEXT NOT NULL,
    kind TEXT NOT NULL CHECK(kind IN ('rom_directory','steam','playlist')),
    display_name TEXT NOT NULL,
    config TEXT NOT NULL DEFAULT '{}',
    last_scan_at TEXT,
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS library_items (
    id TEXT PRIMARY KEY,
    source_id TEXT NOT NULL REFERENCES library_sources(id) ON DELETE CASCADE,
    game_id TEXT REFERENCES games(id),
    external_id TEXT NOT NULL,
    title TEXT NOT NULL,
    installed INTEGER,
    last_seen_at TEXT,
    version INTEGER NOT NULL DEFAULT 1,
    updated_at TEXT NOT NULL,
    UNIQUE(source_id, external_id)
);
CREATE INDEX IF NOT EXISTS idx_items_external ON library_items(external_id);

CREATE TABLE IF NOT EXISTS rom_files (
    id TEXT PRIMARY KEY,
    item_id TEXT NOT NULL REFERENCES library_items(id) ON DELETE CASCADE,
    uri TEXT NOT NULL,
    path TEXT,
    format TEXT,
    size INTEGER NOT NULL DEFAULT 0,
    mtime TEXT,
    hash TEXT,
    UNIQUE(item_id, uri)
);

CREATE TABLE IF NOT EXISTS platform_accounts (
    id TEXT PRIMARY KEY,
    kind TEXT NOT NULL,
    display_name TEXT,
    external_id TEXT,
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS emulator_profiles (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    system TEXT NOT NULL,
    scope TEXT NOT NULL,
    os TEXT NOT NULL,
    executable_path TEXT,
    package_id TEXT,
    args_template TEXT NOT NULL DEFAULT '',
    rom_extensions TEXT NOT NULL DEFAULT '',
    launch_mode TEXT NOT NULL DEFAULT 'direct',
    is_template INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS core_mappings (
    id TEXT PRIMARY KEY,
    profile_id TEXT NOT NULL REFERENCES emulator_profiles(id) ON DELETE CASCADE,
    board TEXT NOT NULL,
    core TEXT NOT NULL,
    UNIQUE(profile_id, board)
);

CREATE TABLE IF NOT EXISTS play_sessions (
    id TEXT PRIMARY KEY,
    item_id TEXT NOT NULL,
    device_id TEXT NOT NULL,
    started_at TEXT NOT NULL,
    ended_at TEXT,
    duration_secs INTEGER NOT NULL DEFAULT 0,
    synced INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE IF NOT EXISTS metadata_cache (
    cache_key TEXT PRIMARY KEY,
    source TEXT NOT NULL,
    payload TEXT NOT NULL,
    etag TEXT,
    fetched_at TEXT NOT NULL,
    expires_at TEXT
);

CREATE TABLE IF NOT EXISTS app_settings (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS scan_jobs (
    id TEXT PRIMARY KEY,
    source_id TEXT NOT NULL,
    status TEXT NOT NULL,
    discovered INTEGER NOT NULL DEFAULT 0,
    identified INTEGER NOT NULL DEFAULT 0,
    ignored INTEGER NOT NULL DEFAULT 0,
    errors INTEGER NOT NULL DEFAULT 0,
    started_at TEXT,
    finished_at TEXT
);

CREATE TABLE IF NOT EXISTS sync_outbox (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    entity TEXT NOT NULL,
    entity_id TEXT NOT NULL,
    op TEXT NOT NULL CHECK(op IN ('upsert','delete')),
    payload TEXT,
    updated_at TEXT NOT NULL,
    version INTEGER NOT NULL,
    pushed INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX IF NOT EXISTS idx_outbox_pending ON sync_outbox(pushed);

CREATE TABLE IF NOT EXISTS package_installations (
    id TEXT PRIMARY KEY,
    package_id TEXT NOT NULL,
    release_id TEXT NOT NULL,
    version TEXT NOT NULL,
    installed_dir TEXT NOT NULL,
    installed_at TEXT NOT NULL,
    active INTEGER NOT NULL DEFAULT 1
);

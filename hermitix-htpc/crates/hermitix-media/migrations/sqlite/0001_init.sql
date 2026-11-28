-- 0001 media.db（03 卷 §4.1 + §5.1 outbox 逐字 + §4 共同件 schema_version/items 视图）
-- 本地全缓存化（服务端 MySQL+S3=真相）；时间列统一 TXT_NOW=P2 ISO-8601 UTC 毫秒。
CREATE TABLE IF NOT EXISTS media_items (
    id             TEXT PRIMARY KEY NOT NULL,
    title          TEXT NOT NULL,
    title_raw      TEXT, object_key TEXT,         -- title_raw=原始文件名标题（刮削前 fallback 展示）
    category_id    TEXT,
    library_id     TEXT,
    file_size      INTEGER,
    duration       INTEGER,                     -- 秒
    width          INTEGER, height INTEGER,
    format         TEXT,
    cover_thumb_id TEXT,                        -- -> meta.thumbnails(domain='media',variant='t')
    watched        INTEGER NOT NULL DEFAULT 0,  -- 从 meta.playback_progress 反写，列表首帧免 JOIN
    last_position  INTEGER NOT NULL DEFAULT 0,
    rating         INTEGER,                     -- 分级（COM-12 查询层过滤依据，1=普通/2=青少年/3=成人）
    created_at     TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
    updated_at     TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
    deleted        INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX IF NOT EXISTS idx_media_title ON media_items(deleted, title);
CREATE INDEX IF NOT EXISTS idx_media_cat   ON media_items(deleted, category_id);
CREATE INDEX IF NOT EXISTS idx_media_rating ON media_items(rating, deleted) WHERE deleted = 0;

CREATE TABLE IF NOT EXISTS media_categories (
    id         TEXT PRIMARY KEY NOT NULL,
    parent_id  TEXT,                            -- 自引用 FK 不开外键约束（域内树由服务端保证，客户端只读投影）
    name       TEXT NOT NULL,
    icon       TEXT, sort INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
    updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
    deleted    INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE IF NOT EXISTS media_transcode_tasks (
    task_id    TEXT PRIMARY KEY NOT NULL,
    media_id   TEXT NOT NULL,
    profile    TEXT,                            -- 服务端转码档位名（档位归属归服务端，MED-23）
    status     TEXT NOT NULL CHECK(status IN ('pending','running','ready','failed','canceled')),
    hls_ready  INTEGER NOT NULL DEFAULT 0,      -- PlayResponse.transcode_available
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
    updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);
CREATE INDEX IF NOT EXISTS idx_transcode_media ON media_transcode_tasks(media_id, status);

CREATE TABLE IF NOT EXISTS media_marks (        -- MED-25 降级链：每 Profile 每影片一个手动跳过点行
    media_id     TEXT PRIMARY KEY NOT NULL,
    intro_secs   INTEGER,
    outro_secs   INTEGER,
    auto_detected INTEGER NOT NULL DEFAULT 0,   -- 1=来自服务端章节标记（intro_start/end）
    updated_at   TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);

CREATE TABLE IF NOT EXISTS sync_outbox (          -- §5.1 逐字复用：本域写 WAL，同库同事务（§1.5 红线）
    id              INTEGER PRIMARY KEY AUTOINCREMENT,
    entity_type     TEXT NOT NULL,               -- 本地实体名（单数小写），media 登记实体=media_item
    entity_id       TEXT NOT NULL,
    op              TEXT NOT NULL CHECK(op IN ('upsert','delete')),
    payload         TEXT,                        -- JSON 快照；delete 时为空（墓碑只需 id）
    payload_version INTEGER NOT NULL DEFAULT 1,  -- payload schema 版本（§5.2 幂等键成分）
    client_seq      INTEGER NOT NULL,            -- 本设备单调序号
    base_cursor     INTEGER,                     -- 写入时本实体 sync_state.cursor 快照
    pushed          INTEGER NOT NULL DEFAULT 0,
    attempts        INTEGER NOT NULL DEFAULT 0, last_error TEXT, -- 重试预算（8 次入 dead-letter，pushed=-1 约定待人工）
    force_flag      INTEGER NOT NULL DEFAULT 0,  -- 2026-11 协议预留列
    batch_id        TEXT, created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')) -- batch_id：已入批次号（NULL=未入批）
);
CREATE INDEX IF NOT EXISTS idx_outbox_pending ON sync_outbox(pushed, id) WHERE pushed = 0;
CREATE INDEX IF NOT EXISTS idx_outbox_entity  ON sync_outbox(entity_type, entity_id, id DESC);

CREATE TABLE IF NOT EXISTS schema_version (      -- §4 共同件：权威=PRAGMA user_version，本表为可读镜像行
    db_name    TEXT PRIMARY KEY NOT NULL DEFAULT 'media',
    version    INTEGER NOT NULL DEFAULT 1,
    applied_at TEXT,
    note       TEXT
);

CREATE VIEW IF NOT EXISTS items AS
SELECT id, title, 'media' AS domain, cover_thumb_id, updated_at, deleted FROM media_items;

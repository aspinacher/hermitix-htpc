-- 0001 vision.db（03 卷 §4.2 定稿 + db-02 §3.3 六表展开；§5.1 sync_outbox + §4 共同件 schema_version/items 视图）
-- 本地全缓存化（2026-11-26 14:26 裁决：服务端 MySQL+S3=唯一真相，本库只做服务端投影的本地读模型）。
-- 时间列统一 TXT_NOW=TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))（03 §1 导言）。
-- photos/vision_uploads/items 视图=03 §4.2 逐字；六表=db-02 §3.3 原样展开（(...) 恢复 TXT_NOW 全形式）；
-- sync_outbox/schema_version=media 0001_init.sql 公共件范本逐字复用。
-- T-VIS-07：vision 实体未注册服务端同步名单，本批 sync_outbox 零生产者（表按 §5.1 九库各一份纪律必须具备）。

CREATE TABLE IF NOT EXISTS photos (
    id             TEXT PRIMARY KEY NOT NULL,
    object_key     TEXT,
    file_size      INTEGER,
    width          INTEGER, height INTEGER, format TEXT,
    taken_at       TEXT,                        -- 拍摄时间（EXIF/服务端），时间线排序键
    thumb_key      TEXT,                        -- 服务端 thumb object key
    categories_csv TEXT,                        -- 服务端聚合列，禁作过滤键（真过滤走 photo_categories）
    anno_count     INTEGER NOT NULL DEFAULT 0, tags_csv TEXT,
    camera TEXT, lens TEXT, iso INTEGER, aperture TEXT, shutter TEXT, gps TEXT,  -- EXIF：机身/镜头/感光/光圈/快门/GPS（04 §4.2 实证；VIS-04 收缩为展示）
    favorite       INTEGER NOT NULL DEFAULT 0,  -- 本地置顶；服务端无 favorite 表（实证），不同步
    album_id       TEXT,
    description    TEXT,                        -- VIS-16 解说兜底源（端点列 M4+）
    deleted        INTEGER NOT NULL DEFAULT 0,
    deleted_at     TEXT,                        -- VIS-35 软删起点
    purge_after    TEXT,                        -- deleted_at + 30 天（§7.2）
    created_at     TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
    updated_at     TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);
CREATE INDEX IF NOT EXISTS idx_photos_taken  ON photos(deleted, taken_at DESC);
CREATE INDEX IF NOT EXISTS idx_photos_album  ON photos(album_id, deleted);
CREATE INDEX IF NOT EXISTS idx_photos_purge  ON photos(purge_after) WHERE purge_after IS NOT NULL;
CREATE INDEX IF NOT EXISTS idx_photos_fav    ON photos(favorite, deleted) WHERE deleted = 0 AND favorite = 1;

CREATE TABLE IF NOT EXISTS vision_uploads (     -- VIS-36：队列持久化 = 崩溃/重启后可恢复
    id           TEXT PRIMARY KEY NOT NULL,     -- 本域 UUID（客户端生成，不同步）
    photo_ref    TEXT,
    file_path    TEXT,                          -- 本机待传路径（§9 敏感列：禁入日志/遥测）
    status       TEXT NOT NULL CHECK(status IN ('queued','uploading','done','failed','canceled')),
    attempts     INTEGER NOT NULL DEFAULT 0, last_error TEXT,
    created_at   TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
    updated_at   TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);
CREATE INDEX IF NOT EXISTS idx_uploads_status ON vision_uploads(status, created_at);

-- 六表：db-02 §3.3 原样展开（03 §4.2 明示「DDL 从略，施工时照该节原样展开」）。
CREATE TABLE IF NOT EXISTS vision_categories (
    id         TEXT PRIMARY KEY NOT NULL,
    name       TEXT NOT NULL,
    color      TEXT,
    sort       INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
    updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);
CREATE TABLE IF NOT EXISTS vision_albums (
    id         TEXT PRIMARY KEY NOT NULL,
    name       TEXT NOT NULL,
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
    updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);
CREATE TABLE IF NOT EXISTS vision_tags (
    id         TEXT PRIMARY KEY NOT NULL,
    name       TEXT NOT NULL,
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
    updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);
CREATE TABLE IF NOT EXISTS photo_categories (
    photo_id    TEXT NOT NULL,
    category_id TEXT NOT NULL,
    PRIMARY KEY(photo_id, category_id)
) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS photo_tags (
    photo_id TEXT NOT NULL,
    tag_id   TEXT NOT NULL,
    PRIMARY KEY(photo_id, tag_id)
) WITHOUT ROWID;

CREATE TABLE IF NOT EXISTS annotations (          -- VIS-16 narration / manual annotation projection
    id         TEXT PRIMARY KEY NOT NULL,
    photo_id   TEXT NOT NULL,
    kind       TEXT NOT NULL DEFAULT 'text',      -- text | rect | arrow
    payload    TEXT NOT NULL DEFAULT '{}',
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
    updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
    deleted    INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX IF NOT EXISTS idx_anno_photo ON annotations(photo_id, deleted);

CREATE TABLE IF NOT EXISTS sync_outbox (          -- §5.1 逐字复用：本域写 WAL，同库同事务（§1.5 红线）
    id              INTEGER PRIMARY KEY AUTOINCREMENT,
    entity_type     TEXT NOT NULL,               -- 本地实体名（单数小写）；T-VIS-07：本批零登记实体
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
    db_name    TEXT PRIMARY KEY NOT NULL DEFAULT 'vision',
    version    INTEGER NOT NULL DEFAULT 1,
    applied_at TEXT,
    note       TEXT
);

CREATE VIEW IF NOT EXISTS items AS
SELECT id, COALESCE(description,'') AS title, 'vision' AS domain, thumb_key AS cover_thumb_id, updated_at, deleted FROM photos;

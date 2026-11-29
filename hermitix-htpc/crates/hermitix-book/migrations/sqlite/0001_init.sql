-- 0009 book.db：全表缓存镜像/本地优先（§4.4 定位声明）；rusqlite bundled 单栈
CREATE TABLE IF NOT EXISTS books (                -- Book 镜像（04 §4.4 字段级实测，B10 复核）
    id            TEXT PRIMARY KEY NOT NULL,     -- 服务端 book.id
    user_id       TEXT NOT NULL,                 -- 归属（D-BOO-01：search/findById/read 无 userId 过滤，本列溯源；共享库呈现兜底，属主过滤 SQL 已备）
    title         TEXT NOT NULL,
    author        TEXT,                          -- 单值字符串列（非数组；服务端无 authors 实体→分组走 v_books_by_author 派生视图）
    format        TEXT NOT NULL CHECK(format IN ('pdf','epub')),  -- 仅两种（无 cbz）；上传契约同域
    object_key    TEXT NOT NULL,                 -- S3 键（/read=presign JSON 直链，非章节内容端点；PDF 直开/EPUB epubjs 客户端自理）
    file_size     INTEGER NOT NULL,
    offline       INTEGER NOT NULL DEFAULT 0,    -- BOO-25 已下载标记（1=cache/downloads 有本体；镜像刷新不清除，生命周期归 book_downloads）
    cover_thumb_id TEXT,                         -- 本地派生（服务端无封面字段：pdf/epub 格式图标或首面缩略图键）
    deleted       INTEGER NOT NULL DEFAULT 0,
    deleted_at    TEXT,
    fetched_at    TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
    created_at    TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')), updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))   -- created_at=服务端 createdAt 镜像；updated_at=本地刷新时刻（I3）
);
CREATE INDEX IF NOT EXISTS idx_book_user   ON books(user_id, deleted, updated_at DESC);
CREATE INDEX IF NOT EXISTS idx_book_title  ON books(deleted, title);                -- q 检索 + items 视图标题前缀
CREATE INDEX IF NOT EXISTS idx_book_author ON books(deleted, author);              -- v_books_by_author GROUP BY 兜底
CREATE INDEX IF NOT EXISTS idx_book_fmt    ON books(format, deleted) WHERE deleted = 0;

CREATE TABLE IF NOT EXISTS bookmarks (            -- 本地优先：书签/笔记（annotations 端点服务端不存在，planned 12 端点族 T-BOO-04）
    id          TEXT PRIMARY KEY NOT NULL,       -- 客户端 UUIDv4（P6）
    user_id     TEXT NOT NULL,
    book_id     TEXT NOT NULL,
    kind        TEXT NOT NULL CHECK(kind IN ('bookmark','note')),
    position    TEXT,                            -- 不透明串（页码/CFI 串；BOO-G03 无语义标定→不同步前不透传 schema 语义、客户端只原样存取）
    note        TEXT,                            -- kind='note' 正文
    color       TEXT,
    deleted_at  TEXT,                            -- tombstone（本地删除；服务端点落地后随 ADR 一并处理）
    created_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')), updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);
CREATE INDEX IF NOT EXISTS idx_bookmark_book ON bookmarks(book_id, updated_at DESC);
CREATE INDEX IF NOT EXISTS idx_bookmark_user ON bookmarks(user_id, updated_at);

CREATE TABLE IF NOT EXISTS book_wants (           -- BOO-24 想读清单（想读端点 planned；本地表）
    user_id    TEXT NOT NULL DEFAULT 'local',
    book_id    TEXT NOT NULL,
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')), updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
    PRIMARY KEY (user_id, book_id)
);

CREATE TABLE IF NOT EXISTS book_downloads (       -- BOO-25 离线下载任务态（本体在 cache/downloads，本表只记任务与完成度）
    id          TEXT PRIMARY KEY NOT NULL,
    user_id     TEXT NOT NULL,
    book_id     TEXT NOT NULL,
    stage       TEXT NOT NULL DEFAULT 'queued' CHECK(stage IN ('queued','downloading','done','failed')),
    bytes_done  INTEGER NOT NULL DEFAULT 0,
    file_size   INTEGER,
    local_path  TEXT,                            -- §9 敏感列：禁入日志
    error       TEXT,
    retry       INTEGER NOT NULL DEFAULT 0,
    created_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')), updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);
CREATE INDEX IF NOT EXISTS idx_book_dl_stage ON book_downloads(stage, created_at);
CREATE INDEX IF NOT EXISTS idx_book_dl_user  ON book_downloads(user_id, updated_at DESC);

CREATE VIEW IF NOT EXISTS v_books_by_author AS    -- 本地派生：按作者分组（服务端无 authors 实体、禁入 outbox）
SELECT author, COUNT(*) AS book_count, MIN(created_at) AS first_added
FROM books WHERE deleted = 0 AND author IS NOT NULL GROUP BY author;

CREATE VIEW IF NOT EXISTS items AS                -- §4 共同件六列契约定型（COM-04/COM-11 聚合）
SELECT id, title, 'book' AS domain, cover_thumb_id, updated_at, deleted FROM books;

CREATE TABLE IF NOT EXISTS sync_outbox (         -- §5.1 逐字复用：book 业务写与本表同库同事务（§1.5 红线）
    id              INTEGER PRIMARY KEY AUTOINCREMENT,
    entity_type     TEXT NOT NULL,                -- book 域当前无登记同步实体（M5 服务端扩展 + ADR 后按 02 §5.5 登记）
    entity_id       TEXT NOT NULL,
    op              TEXT NOT NULL CHECK(op IN ('upsert','delete')),
    payload         TEXT,
    payload_version INTEGER NOT NULL DEFAULT 1,
    client_seq      INTEGER NOT NULL,
    base_cursor     INTEGER,
    pushed          INTEGER NOT NULL DEFAULT 0,
    attempts        INTEGER NOT NULL DEFAULT 0, last_error TEXT,
    force_flag      INTEGER NOT NULL DEFAULT 0,
    batch_id        TEXT, created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);
CREATE INDEX IF NOT EXISTS idx_outbox_pending ON sync_outbox(pushed, id) WHERE pushed = 0;
CREATE INDEX IF NOT EXISTS idx_outbox_entity  ON sync_outbox(entity_type, entity_id, id DESC);

CREATE TABLE IF NOT EXISTS schema_version (        -- §4 共同件：权威=PRAGMA user_version
    db_name    TEXT PRIMARY KEY NOT NULL DEFAULT 'book',
    version    INTEGER NOT NULL DEFAULT 1,
    applied_at TEXT,
    note       TEXT
);

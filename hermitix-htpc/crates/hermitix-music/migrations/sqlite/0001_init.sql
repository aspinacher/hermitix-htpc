-- 0008 music.db（S1.5 B9 契约盘点实测定稿）：全表缓存镜像/本地优先；rusqlite bundled 单栈
CREATE TABLE IF NOT EXISTS music_track_cache (     -- Track 镜像（04 §4.3 字段级实测，B9 复核）
    id              TEXT PRIMARY KEY NOT NULL,    -- 服务端 music_track.id
    album_id        TEXT NOT NULL,
    user_id         TEXT NOT NULL,                -- 服务端归属（D-MUS-01 全库可见，本列溯源；共享库呈现=不加过滤，私有库终裁后强制 user_id=?）
    object_key      TEXT NOT NULL,                -- S3 键（stream=presign JSON 直链，非 206 二进制流；Range 客户端自理）
    file_size       INTEGER,
    title           TEXT NOT NULL,
    track_no        INTEGER,
    format          TEXT NOT NULL,                -- 扫描落盘容器后缀（服务端不限定取值域，不开 CHECK 闭集）
    duration_seconds INTEGER,                     -- 秒非毫秒；扫描不写入恒 NULL（T-MUS-08）→客户端对直链本地解析兜底
    artist_name     TEXT,
    album_name      TEXT,
    rating          INTEGER,                      -- MUS-04 评分客户端本地兜底列（0~5；服务端实体无 rating 字段【04 #17】；不跨 Profile 同步、不入 outbox）
    cover_key       TEXT,                         -- 封面 key 本地派生（目录约定 + meta.thumbnails；Artist/Album 无封面字段 T-MUS-07；非投影列、不同步）
    deleted         INTEGER NOT NULL DEFAULT 0,
    deleted_at      TEXT,
    fetched_at      TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),  -- 镜像拉取时刻（新鲜度/LRU 判据）
    created_at      TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')), updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))   -- created_at=服务端 createdAt 镜像；updated_at=本地刷新时刻（I3）
);
CREATE INDEX IF NOT EXISTS idx_music_track_user   ON music_track_cache(user_id, deleted, updated_at DESC);
CREATE INDEX IF NOT EXISTS idx_music_track_title  ON music_track_cache(deleted, title);                -- q 检索（title LIKE）+ items 视图标题前缀
CREATE INDEX IF NOT EXISTS idx_music_track_album  ON music_track_cache(album_id, deleted, track_no);   -- albums/{id}/tracks（ORDER BY track_no,title）
CREATE INDEX IF NOT EXISTS idx_music_track_artist ON music_track_cache(deleted, artist_name);          -- 曲目按艺人浏览兜底
CREATE INDEX IF NOT EXISTS idx_music_track_fmt    ON music_track_cache(format, deleted) WHERE deleted = 0;

CREATE TABLE IF NOT EXISTS music_artist_cache (    -- Artist 镜像 {id,name,createdAt} 极简
    id          TEXT PRIMARY KEY NOT NULL,
    name        TEXT NOT NULL,
    cover_key   TEXT,                              -- 本地派生（T-MUS-07；服务端无封面字段）
    deleted     INTEGER NOT NULL DEFAULT 0,
    deleted_at  TEXT,
    fetched_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
    created_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')), updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);
CREATE INDEX IF NOT EXISTS idx_music_artist_name ON music_artist_cache(deleted, name);

CREATE TABLE IF NOT EXISTS music_album_cache (     -- Album 镜像 {id,artistId,name,createdAt} 极简
    id          TEXT PRIMARY KEY NOT NULL,
    artist_id   TEXT NOT NULL,
    name        TEXT NOT NULL,
    cover_key   TEXT,                              -- 本地派生（T-MUS-07）
    deleted     INTEGER NOT NULL DEFAULT 0,
    deleted_at  TEXT,
    fetched_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
    created_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')), updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);
CREATE INDEX IF NOT EXISTS idx_music_album_artist ON music_album_cache(artist_id, deleted, name);      -- artists/{id}/albums（服务端 ORDER BY name）
CREATE INDEX IF NOT EXISTS idx_music_album_name   ON music_album_cache(deleted, name);

CREATE TABLE IF NOT EXISTS music_favorites (       -- 收藏镜像（写模型 per-user；favoriteTime 查询带出态落本列）
    user_id      TEXT NOT NULL,
    track_id     TEXT NOT NULL,
    favorited_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),  -- 服务端 favorite_time 镜像（收藏查询兜底按本列倒序）
    created_at   TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')), updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
    PRIMARY KEY (user_id, track_id)                -- countByUser 判重幂等（POST 重复收藏静默）；唯一性与服务端写模型一致（不同于歌单曲目 D-MUS-03）
);
CREATE INDEX IF NOT EXISTS idx_music_fav_list ON music_favorites(user_id, favorited_at DESC);

CREATE TABLE IF NOT EXISTS music_playlists (       -- 歌单镜像 + MUS-03 家庭共建 LWW 实体
    id          TEXT PRIMARY KEY NOT NULL,
    user_id     TEXT NOT NULL,                     -- 归属（D-MUS-02：服务端写路由无属主校验，客户端不做越权兜底；读取侧仍按 user_id 过滤）
    name        TEXT NOT NULL,
    shared      INTEGER NOT NULL DEFAULT 0,        -- 1=家庭共建（多 Profile 同写；冲突合并走 §5.3 LWW，games 同款）
    deleted     INTEGER NOT NULL DEFAULT 0,
    deleted_at  TEXT,
    created_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')), updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))       -- updated_at=LWW 主比较键
);
CREATE INDEX IF NOT EXISTS idx_music_pl_user   ON music_playlists(user_id, deleted, updated_at DESC);
CREATE INDEX IF NOT EXISTS idx_music_pl_shared ON music_playlists(shared, updated_at DESC) WHERE shared = 1;

CREATE TABLE IF NOT EXISTS music_playlist_tracks ( -- 歌单曲目：本地累积态（T-MUS-03 无读端点）+ D-MUS-03 忠实镜像
    id           INTEGER PRIMARY KEY AUTOINCREMENT,-- 行 id：服务端与契约均无行 id 端点，D-MUS-03 语境下唯一可单条定位的键
    playlist_id  TEXT NOT NULL,
    track_id     TEXT NOT NULL,
    position     INTEGER NOT NULL,                -- 从 1 递增=max+1（服务端 addTrack 口径；重复入队各自占位）
    dirty        INTEGER NOT NULL DEFAULT 0,      -- 1=本地已写、待服务端确认（写后即累积；重推后清零）
    created_at   TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')), updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
    -- 不建 (playlist_id,track_id) 唯一索引：服务端无唯一约束（D-MUS-03），客户端镜像必须忠实容纳重复行
);
CREATE INDEX IF NOT EXISTS idx_music_plt_list  ON music_playlist_tracks(playlist_id, position);
CREATE INDEX IF NOT EXISTS idx_music_plt_track ON music_playlist_tracks(playlist_id, track_id);         -- DELETE /tracks/{trackId} 一次删全部同曲目行（非唯一）

CREATE TABLE IF NOT EXISTS music_play_queues (     -- MUS-25 运行时队列持久化快照（本地、不同步）
    user_id      TEXT NOT NULL DEFAULT 'local',
    items_json   TEXT,                            -- 有序 track_id 数组 + 上下文（来源 album/playlist）
    current_index INTEGER NOT NULL DEFAULT 0,
    created_at   TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')), updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
    PRIMARY KEY (user_id)
);

CREATE TABLE IF NOT EXISTS lyrics_cache (          -- MUS-15 歌词客户端兜底（服务端端点已删；纯本地、不同步）
    track_id     TEXT PRIMARY KEY NOT NULL,
    source       TEXT NOT NULL CHECK(source IN ('embedded','sidecar')),  -- LRC 内嵌标签 / 同目录 .lrc
    lrc_text     TEXT,
    offset_ms    INTEGER,
    fetched_at   TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')), created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')), updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);

CREATE TABLE IF NOT EXISTS music_scan_state (      -- scan 域级单行：态 + 最近一次计数（无独立同步对象）
    id                INTEGER PRIMARY KEY CHECK(id = 1),  -- 单行约束（同 meta.update_state）
    status            TEXT NOT NULL DEFAULT 'idle' CHECK(status IN ('idle','running')),  -- scan 同步返回计数；vision {paths?}→{started} 异步态不同构，注释勿互抄
    last_prefix       TEXT,
    last_objects      INTEGER, last_added INTEGER, last_refreshed INTEGER, last_skipped INTEGER,  -- {prefix,objects,added,refreshed,skipped} 计数
    last_run_at       TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
    created_at        TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')), updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);

CREATE VIEW IF NOT EXISTS items AS                  -- §4 共同件六列契约定型（COM-04/COM-11 聚合）
SELECT id, title, 'music' AS domain, cover_key AS cover_thumb_id, updated_at, deleted FROM music_track_cache;

CREATE TABLE IF NOT EXISTS sync_outbox (           -- §5.1 逐字复用：music 业务写与本表同库同事务（§1.5 红线）
    id              INTEGER PRIMARY KEY AUTOINCREMENT,
    entity_type     TEXT NOT NULL,                  -- music_playlist/music_favorite（ADR 前仅此两实体；曲目/艺人/专辑/play_queue/lyrics_cache 非同步实体）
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
    db_name    TEXT PRIMARY KEY NOT NULL DEFAULT 'music',
    version    INTEGER NOT NULL DEFAULT 1,
    applied_at TEXT,
    note       TEXT
);

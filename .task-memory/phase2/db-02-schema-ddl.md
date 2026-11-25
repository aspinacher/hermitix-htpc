# db-02 Table Structure and Index DDL

> Author: 储海量 (data-model engineer), team fusion-refactor. Phase 2 deliverable 2/4.
> Companion: db-01-model.md (layout/pool decisions). Pure ASCII per lead's gateway rule.
> Every "迁移来源" column traces to real old code. Server truth is cited from
> hermitix-htpc-server/plugins/*/src/main/resources/db/migration/V1__*.sql.

---

## 1. Global conventions (apply to all tables)

1. Naming: snake_case, plural table names, `idx_<table>_<cols>` indexes; domain DBs are
   ATTACHed under their domain alias (`media`, `vision`, `music`, `book`, `lobby`) so the same
   table name may exist in several DBs (hence `items` views are always alias-qualified).
2. Types: TEXT (ISO-8601 UTC with ms) for all timestamps; INTEGER for booleans (0/1) and
   counters; REAL for ratings; BLOB only for raw bytes not better stored as files. No ENUM -
   use TEXT + CHECK(in (...)) where the set is closed (lobby already does this: `kind IN (...)`).
3. Time format: ONE format only - `strftime('%Y-%m-%dT%H:%M:%fZ','now')` style, millisecond
   precision, trailing Z. The old lobby code has TWO broken writers for the same column
   (ISO vs epoch-millis vs `Duration{...}` debug) - see db-03 known-diffs #2/#3; the new schema
   forbids all of them.
4. Every table has `created_at TEXT NOT NULL DEFAULT (strftime(...))` and
   `updated_at TEXT NOT NULL DEFAULT (strftime(...))`.
5. Soft delete: `deleted INTEGER NOT NULL DEFAULT 0` (+ optional `deleted_at`), except cache
   rows (thumbnails/presign/metadata_cache/sync_outbox/sync_conflicts) which are hard-deleted.
6. JSON: allowed only in payload/aggregate columns never used as a filter/sort key
   (`payload`, `config`, `extra_json`, `categories_csv`). Anything queried gets a real column.
   Rationale documented in arch-05 §5.1 (SQL retrieval is why SQLite won over sled/redb).
7. Ids: TEXT UUIDv4 (client-generated) except lobby Steam import which uses deterministic
   ids (`steam-<appid>`, `ident-steam-<appid>`, `item-steam-<appid>`, games_ui.rs:188-214) -
   keep that determinism, it is what makes cross-device dedup work.

---

## 2. Logical model

### 2.1 meta.db - kv_store / schema_version

| field | type | null | default | note |
|---|---|---|---|---|
| key | TEXT PK | no | - | namespaced: `net.server_url`, `ui.theme`, `import.media.done`, `sync_state.<entity>` |
| value | TEXT | no | - | JSON for structured values, plain text otherwise |
| created_at | TEXT | no | now | |
| updated_at | TEXT | no | now | bumps on every write (watch/monitoring) |

迁移来源: media/cache.rs `cfg(key,value)` table (cache.rs:5,36-39) + `last_server`/`last_token`
constants (cache.rs:6,54); lobby `app_settings` (hermit-db migrations 0001:113-116); vision
config.json keymap (vision/config.rs:38-60) moves here (or to config.toml - see db-03 §2.3).

| schema_version field | type | note |
|---|---|---|
| db_name | TEXT PK | `meta`, `media`, ... |
| version | INTEGER | mirrors PRAGMA user_version (readable without pragma) |
| applied_at | TEXT | last migration time |
| note | TEXT | migration id applied |

### 2.2 meta.db - thumbnails (index + quota; blobs on disk)

| field | type | null | default | note |
|---|---|---|---|---|
| domain | TEXT | no | - | media/vision/music/book |
| item_id | TEXT | no | - | server item id |
| variant | TEXT | no | - | `t` (grid thumb) / `f` (full preview) - keeps vision's `:t`/`:f` key scheme (vision cache.rs:66-69) |
| file | TEXT | no | - | relative path under profiles/<p>/cache/thumbs/ |
| bytes | INTEGER | no | 0 | actual size on disk |
| width/height | INTEGER | yes | null | from the decoded image |
| checksum | TEXT | yes | null | optional integrity |
| created_at | TEXT | no | now | |
| access_at | TEXT | no | now | **LRU key** (replaces mtime) |
| hit_count | INTEGER | no | 0 | diagnostics for quota tuning |

PK (domain, item_id, variant). 迁移来源: NEW (no old index existed; vision kept only files +
mtime, cache.rs:20-52). The `:f`/`:t` orphan-sweep pitfall (vision cache.rs:65-70 comment
"否则后缀键被误判孤儿清理") is fixed by making variant a real column.

### 2.3 meta.db - presign_urls

| field | type | null | default | note |
|---|---|---|---|---|
| domain | TEXT | no | - | media/music (stream), vision (full) |
| item_id | TEXT | no | - | |
| purpose | TEXT | no | - | `direct` / `proxy` / `hls` |
| url | TEXT | no | - | presigned or server proxy URL |
| headers_json | TEXT | yes | null | e.g. Authorization needed for proxy |
| expires_at | TEXT | no | - | from server (media PlayResponse.expires_at, api_client.rs:13) |
| created_at | TEXT | no | now | |

PK (domain, item_id, purpose); housekeeping: `DELETE WHERE expires_at < now`.

### 2.4 meta.db - playback_progress (cross-domain projection)

| field | type | null | default | note |
|---|---|---|---|---|
| user_id | TEXT | no | 'local' | server user id (media V1 user_id DEFAULT 'local', media V1__init.sql:83) |
| domain | TEXT | no | - | media / music / vision |
| media_id | TEXT | no | - | server item id |
| position_seconds | INTEGER | no | 0 | |
| duration_seconds | INTEGER | yes | null | |
| progress_ratio | REAL | yes | null | position/duration, for "watched" filtering |
| device_id | TEXT | no | 'unknown' | reporting device (observability only - NOT part of the key, see below) |
| completed | INTEGER | no | 0 | position/duration >= 0.9 |
| dirty | INTEGER | no | 0 | 1 = needs push (heartbeat / final report) |
| updated_at | TEXT | no | now | |
| created_at | TEXT | no | now | |

PK (user_id, domain, media_id).

> **CORRECTION to the task brief**: the brief says the server key is "media_id+device_id".
> Server truth (hermitix-htpc-server/plugins/media/.../V1__init.sql:81-89 + V3__category_binding.sql
> `uk_playback_user_item UNIQUE (user_id, item_id)`) is **(user_id, item_id)** with `device_id`
> carried only in `Principal`/audit. book is identical:
> `uk_book_progress UNIQUE (user_id, book_id)` (book-plugin V1__book_schema.sql:18-27).
> Device id therefore stays a *column* for diagnostics, never a key component. If the product
> later wants per-device progress, that is a server schema change (ADR), not a client one.

迁移来源: NEW table; data currently comes only from the network
(`POST /api/playback/record`, `GET /api/playback/history?limit=50`, media api_client.rs:79-161).
Old client reports ONLY at stop (gui.rs `if !running { ... record_playback(pos) }`, pos>1.0) - the
new design adds a heartbeat + local projection so continue-watching works offline and the
home page paints without a network round-trip (arch-06 NFR row 3 "media 首屏数据策略").

### 2.5 meta.db - reading_progress + (book.db) bookmarks

reading_progress (meta.db):

| field | type | null | default | note |
|---|---|---|---|---|
| user_id | TEXT | no | - | |
| book_id | TEXT | no | - | |
| cfi | TEXT | yes | null | EPUB canonical fragment identifier; maps 1:1 to server `position VARCHAR(500)` |
| percent | INTEGER | yes | null | |
| dirty | INTEGER | no | 0 | unsent |
| updated_at / created_at | TEXT | no | now | |

PK (user_id, book_id). 迁移来源: NEW (server book_progress exists, client has no local copy).

bookmarks (book.db) - for MED-25-style markers and reading bookmarks:

| field | type | null | default | note |
|---|---|---|---|---|---|
| id | TEXT PK | no | uuid | |
| user_id | TEXT | no | 'local' | |
| book_id | TEXT | no | - | for media items this row is reused with `media_id` set instead |
| media_id | TEXT | yes | null | video bookmark (intro/outro anchors) |
| cfi | TEXT | yes | null | reading position |
| seconds | INTEGER | yes | null | video position |
| kind | TEXT | no | 'bookmark' | CHECK in (bookmark, intro, outro, note) |
| label | TEXT | yes | null | |
| note | TEXT | yes | null | |
| created_at / updated_at | TEXT | no | now | |

迁移来源: NEW (no client-side bookmark storage exists today; MED-25 intro/outro markers were
planned as service-side chapters with manual fallback, pm-03 story "跳过片头").

---

## 3. Physical model - DDL

### 3.1 meta.db (complete, v1)

```sql
PRAGMA journal_mode=WAL;
PRAGMA synchronous=NORMAL;
PRAGMA foreign_keys=ON;
PRAGMA busy_timeout=5000;
PRAGMA user_version=1;

CREATE TABLE IF NOT EXISTS kv_store (
    key        TEXT PRIMARY KEY NOT NULL,
    value      TEXT NOT NULL,
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
    updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);
CREATE TABLE IF NOT EXISTS schema_version (
    db_name    TEXT PRIMARY KEY NOT NULL,
    version    INTEGER NOT NULL DEFAULT 0,
    applied_at TEXT,
    note       TEXT
);

CREATE TABLE IF NOT EXISTS thumbnails (
    domain    TEXT NOT NULL,
    item_id   TEXT NOT NULL,
    variant   TEXT NOT NULL DEFAULT 't',
    file      TEXT NOT NULL,
    bytes     INTEGER NOT NULL DEFAULT 0,
    width     INTEGER,
    height    INTEGER,
    checksum  TEXT,
    hit_count INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
    access_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
    PRIMARY KEY (domain, item_id, variant)
) WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS idx_thumb_lru ON thumbnails(domain, access_at);

CREATE TABLE IF NOT EXISTS presign_urls (
    domain       TEXT NOT NULL,
    item_id      TEXT NOT NULL,
    purpose      TEXT NOT NULL,
    url          TEXT NOT NULL,
    headers_json TEXT,
    expires_at   TEXT NOT NULL,
    created_at   TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
    PRIMARY KEY (domain, item_id, purpose)
);
CREATE INDEX IF NOT EXISTS idx_presign_expiry ON presign_urls(expires_at);

CREATE TABLE IF NOT EXISTS playback_progress (
    user_id          TEXT NOT NULL DEFAULT 'local',
    domain           TEXT NOT NULL,
    media_id         TEXT NOT NULL,
    position_seconds INTEGER NOT NULL DEFAULT 0,
    duration_seconds INTEGER,
    progress_ratio   REAL,
    device_id        TEXT NOT NULL DEFAULT 'unknown',
    completed        INTEGER NOT NULL DEFAULT 0,
    dirty            INTEGER NOT NULL DEFAULT 0,
    created_at       TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
    updated_at       TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
    PRIMARY KEY (user_id, domain, media_id)
);
CREATE INDEX IF NOT EXISTS idx_progress_recent ON playback_progress(user_id, updated_at DESC);

CREATE TABLE IF NOT EXISTS reading_progress (
    user_id    TEXT NOT NULL,
    book_id    TEXT NOT NULL,
    cfi        TEXT,
    percent    INTEGER,
    dirty      INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
    updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
    PRIMARY KEY (user_id, book_id)
);
CREATE INDEX IF NOT EXISTS idx_reading_recent ON reading_progress(user_id, updated_at DESC);
```

Notes: thumbnails uses WITHOUT ROWID (composite PK, tiny rows, helps the LRU sweep);
presign has no `updated_at` (cache row, hard-deleted on expiry).

### 3.2 media.db (v1)

```sql
CREATE TABLE IF NOT EXISTS media_items (          -- projection of GET /api/media rows
    id             TEXT PRIMARY KEY NOT NULL,
    title          TEXT NOT NULL,
    title_raw      TEXT,
    object_key     TEXT,
    category_id    TEXT,
    library_id     TEXT,
    file_size      INTEGER,
    duration       INTEGER,
    width          INTEGER,
    height         INTEGER,
    format         TEXT,
    cover_thumb_id TEXT,                           -- -> meta.thumbnails(domain='media')
    watched        INTEGER NOT NULL DEFAULT 0,     -- denormalized from playback_progress
    last_position  INTEGER NOT NULL DEFAULT 0,
    created_at     TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
    updated_at     TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
    deleted        INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX IF NOT EXISTS idx_media_title ON media_items(deleted, title);
CREATE INDEX IF NOT EXISTS idx_media_cat   ON media_items(deleted, category_id);

CREATE TABLE IF NOT EXISTS media_categories (      -- projection of GET/POST /api/categories
    id         TEXT PRIMARY KEY NOT NULL,
    parent_id  TEXT,
    name       TEXT NOT NULL,
    icon       TEXT,
    sort       INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
    updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
    deleted    INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE IF NOT EXISTS media_transcode_tasks ( -- projection of POST /api/transcode + /{taskId}
    task_id     TEXT PRIMARY KEY NOT NULL,
    media_id    TEXT NOT NULL,
    profile     TEXT,
    status      TEXT NOT NULL,
    hls_ready   INTEGER NOT NULL DEFAULT 0,        -- PlayResponse.transcode_available
    created_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
    updated_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);
CREATE INDEX IF NOT EXISTS idx_transcode_media ON media_transcode_tasks(media_id);

-- 新域接入.md step 8 contract: every domain DB exposes `items`
CREATE VIEW IF NOT EXISTS items AS
SELECT id, title, 'media' AS domain, cover_thumb_id, updated_at, deleted FROM media_items;
```

迁移来源: NEW for all three tables (media today is network-only - arch-06 NFR row 3; the
MediaItem wire shape comes from media/library.rs:38-49 `MediaItem{id,titleRaw,objectKey,fileSize,
duration,width,height}`). Categories/tasks mirror the frozen media contract baseline
(hermitix-htpc-server/contracts/media-contract-baseline.txt:21-44).

### 3.3 vision.db (v1)

```sql
CREATE TABLE IF NOT EXISTS photos (               -- projection of GET /api/vision/photos
    id            TEXT PRIMARY KEY NOT NULL,
    object_key    TEXT,
    file_size     INTEGER,
    width         INTEGER,
    height        INTEGER,
    format        TEXT,
    taken_at      TEXT,
    thumb_key     TEXT,                            -- server thumb object key
    categories_csv TEXT,                           -- server aggregate "color|name" pairs, ';;' sep
    anno_count    INTEGER NOT NULL DEFAULT 0,
    tags_csv      TEXT,
    favorite      INTEGER NOT NULL DEFAULT 0,  -- NOT a server field: vision-plugin V1~V6 has album/tag only, no favorite table (grep evidence); keep for local-only pinning, do not sync
    album_id      TEXT,
    description   TEXT,                            -- VIS-16 slideshow narration source
    created_at    TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
    updated_at    TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
    deleted       INTEGER NOT NULL DEFAULT 0,
    deleted_at    TEXT,                            -- VIS-35 recycle bin
    purge_after   TEXT                             -- deleted_at + 30 days
);
CREATE INDEX IF NOT EXISTS idx_photos_taken ON photos(deleted, taken_at DESC);
CREATE INDEX IF NOT EXISTS idx_photos_album ON photos(album_id, deleted);
CREATE INDEX IF NOT EXISTS idx_photos_purge ON photos(purge_after) WHERE purge_after IS NOT NULL;

CREATE TABLE IF NOT EXISTS vision_categories (id TEXT PRIMARY KEY, name TEXT NOT NULL, color TEXT, sort INTEGER NOT NULL DEFAULT 0, created_at TEXT NOT NULL DEFAULT (...), updated_at TEXT NOT NULL DEFAULT (...));
CREATE TABLE IF NOT EXISTS vision_albums      (id TEXT PRIMARY KEY, name TEXT NOT NULL, created_at TEXT NOT NULL DEFAULT (...), updated_at TEXT NOT NULL DEFAULT (...));
CREATE TABLE IF NOT EXISTS vision_tags        (id TEXT PRIMARY KEY, name TEXT NOT NULL, created_at TEXT NOT NULL DEFAULT (...), updated_at TEXT NOT NULL DEFAULT (...));
CREATE TABLE IF NOT EXISTS photo_categories   (photo_id TEXT NOT NULL, category_id TEXT NOT NULL, PRIMARY KEY(photo_id, category_id));
CREATE TABLE IF NOT EXISTS photo_tags         (photo_id TEXT NOT NULL, tag_id TEXT NOT NULL, PRIMARY KEY(photo_id, tag_id));

CREATE TABLE IF NOT EXISTS annotations (          -- VIS-16 narration / manual annotation projection
    id         TEXT PRIMARY KEY NOT NULL,
    photo_id   TEXT NOT NULL,
    kind       TEXT NOT NULL DEFAULT 'text',      -- text | rect | arrow
    payload    TEXT NOT NULL DEFAULT '{}',
    created_at TEXT NOT NULL DEFAULT (...),
    updated_at TEXT NOT NULL DEFAULT (...),
    deleted    INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX IF NOT EXISTS idx_anno_photo ON annotations(photo_id, deleted);

CREATE VIEW IF NOT EXISTS items AS
SELECT id, COALESCE(description,'') AS title, 'vision' AS domain, thumb_key AS cover_thumb_id, updated_at, deleted FROM photos;
```

迁移来源: NEW; wire fields copied 1:1 from vision/api_client.rs `Photo{id,objectKey,fileSize,width,
height,format,takenAt,createdAt,thumbKey,categoriesCsv,annoCount,tagsCsv}` (lines 11-37).
Soft-delete columns implement VIS-35 (30-day restore), matching pm-03 story "误删后 30 天内可恢复".
(In the DDL above, `(...)` abbreviates the repeated
`TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))` clause; the full form is always that one.)

### 3.4 music.db (v1, beta)

```sql
CREATE TABLE IF NOT EXISTS tracks (
    id               TEXT PRIMARY KEY NOT NULL,
    album_id         TEXT,
    artist_id        TEXT,
    user_id          TEXT NOT NULL DEFAULT 'local',
    object_key       TEXT NOT NULL,
    file_size        INTEGER,
    title            TEXT,
    track_no         INTEGER,
    format           TEXT,
    duration_seconds INTEGER,
    favorite         INTEGER NOT NULL DEFAULT 0,
    created_at       TEXT NOT NULL DEFAULT (...),
    updated_at       TEXT NOT NULL DEFAULT (...),
    deleted          INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX IF NOT EXISTS idx_tracks_album ON tracks(album_id, deleted);
CREATE TABLE IF NOT EXISTS music_artists (id TEXT PRIMARY KEY NOT NULL, name TEXT NOT NULL, created_at TEXT NOT NULL DEFAULT (...), updated_at TEXT NOT NULL DEFAULT (...));
CREATE TABLE IF NOT EXISTS music_albums  (id TEXT PRIMARY KEY NOT NULL, artist_id TEXT, name TEXT NOT NULL, created_at TEXT NOT NULL DEFAULT (...), updated_at TEXT NOT NULL DEFAULT (...));
CREATE TABLE IF NOT EXISTS music_playlists (id TEXT PRIMARY KEY NOT NULL, user_id TEXT NOT NULL, name TEXT NOT NULL, created_at TEXT NOT NULL DEFAULT (...), updated_at TEXT NOT NULL DEFAULT (...));
CREATE TABLE IF NOT EXISTS music_playlist_tracks (id TEXT PRIMARY KEY NOT NULL, playlist_id TEXT NOT NULL, track_id TEXT NOT NULL, position INTEGER NOT NULL, created_at TEXT NOT NULL DEFAULT (...));
CREATE VIEW IF NOT EXISTS items AS
SELECT t.id, COALESCE(t.title,'') AS title, 'music' AS domain, NULL AS cover_thumb_id, t.updated_at, t.deleted FROM tracks t;
```

迁移来源: NEW; mirrors music-plugin V1__music_schema.sql (music_artist/music_album/music_track/
music_favorite/music_playlist/music_playlist_track) minus `favorite` as a separate table
(folded into `tracks.favorite` because the client only needs a boolean for the UI).

### 3.5 book.db (v1, beta)

```sql
CREATE TABLE IF NOT EXISTS books (
    id             TEXT PRIMARY KEY NOT NULL,
    user_id        TEXT NOT NULL DEFAULT 'local',
    title          TEXT NOT NULL,
    author         TEXT,
    format         TEXT NOT NULL,                 -- epub | cbz | pdf
    object_key     TEXT NOT NULL,
    file_size      INTEGER,
    cover_thumb_id TEXT,
    offline        INTEGER NOT NULL DEFAULT 0,    -- BOO-25 downloaded
    created_at     TEXT NOT NULL DEFAULT (...),
    updated_at     TEXT NOT NULL DEFAULT (...),
    deleted        INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX IF NOT EXISTS idx_books_title ON books(deleted, title);
CREATE TABLE IF NOT EXISTS bookmarks (
    id         TEXT PRIMARY KEY NOT NULL,
    user_id    TEXT NOT NULL DEFAULT 'local',
    book_id    TEXT,
    media_id   TEXT,
    cfi        TEXT,
    seconds    INTEGER,
    kind       TEXT NOT NULL DEFAULT 'bookmark',  -- bookmark|intro|outro|note
    label      TEXT,
    note       TEXT,
    created_at TEXT NOT NULL DEFAULT (...),
    updated_at TEXT NOT NULL DEFAULT (...)
);
CREATE INDEX IF NOT EXISTS idx_bookmarks_book ON bookmarks(book_id, kind);
CREATE VIEW IF NOT EXISTS items AS
SELECT id, title, 'book' AS domain, cover_thumb_id, updated_at, deleted FROM books;
```

迁移来源: NEW; `books` mirrors book-plugin V1__book_schema.sql:4-16 (book table incl. user_id
DEFAULT 'local' and uk object_key); reading_progress lives in meta.db (see 2.5).

### 3.6 lobby.db (v1 = verbatim hermit-db 0001 + 0002~0006)

Kept 1:1 with the 6 existing migration files so the F5 importer can copy the old file and keep
its `user_version` (db-03 §3). Tables: games, game_identities, library_sources, library_items,
rom_files, platform_accounts, emulator_profiles, core_mappings, play_sessions, metadata_cache,
app_settings, scan_jobs, sync_outbox, package_installations (0001) + deleted/version columns,
favorites, tags, game_tags, sync_conflicts (0002) + outbox.force_flag (0003) +
emulator_profiles.system->system_name rename (0004) + library_items.deleted (0005) +
favorites.user_id (0006).

```sql
-- sync_outbox v1 (unchanged shape, new supporting columns; see db-03 known-diffs #9)
CREATE TABLE IF NOT EXISTS sync_outbox (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    entity      TEXT NOT NULL,                   -- local table name, e.g. 'games'
    entity_id   TEXT NOT NULL,
    op          TEXT NOT NULL CHECK(op IN ('upsert','delete')),
    payload     TEXT,
    updated_at  TEXT NOT NULL,
    version     INTEGER NOT NULL,
    pushed      INTEGER NOT NULL DEFAULT 0,
    force_flag  INTEGER NOT NULL DEFAULT 0,       -- 0003
    attempts    INTEGER NOT NULL DEFAULT 0,       -- NEW: retry budget
    last_error  TEXT,                             -- NEW: last reject reason
    created_at  TEXT NOT NULL DEFAULT (...)
);
CREATE INDEX IF NOT EXISTS idx_outbox_pending ON sync_outbox(pushed, id);
CREATE INDEX IF NOT EXISTS idx_outbox_entity  ON sync_outbox(entity, entity_id);

-- sync_state v1 (NEW table; replaces app_settings 'sync_cursor' scalar)
CREATE TABLE IF NOT EXISTS sync_state (
    entity      TEXT PRIMARY KEY NOT NULL,
    cursor      INTEGER NOT NULL DEFAULT 0,      -- server sync_journal.id high-water mark
    last_pull_at TEXT,
    full_resync INTEGER NOT NULL DEFAULT 0
);

-- sync_conflicts stays as-is (0002) + a resolved flag for the conflict center UX
ALTER TABLE sync_conflicts ADD COLUMN resolved INTEGER NOT NULL DEFAULT 0;
```

迁移来源: hermit-db migrations/sqlite/0001_init.sql:130-140, 0002_sync.sql:27-33, 0003_force_flag.sql:2.
`sync_state` is NEW: the old engine stored the cursor as `app_settings.value` key 'sync_cursor'
(hermit-sync/lib.rs:315-324,342-346) and `request_resync` wrote the string '0'
(hermit-sync/lib.rs:575-581) - a single scalar cannot express per-entity cursors.

---

## 4. Index plan and typical query patterns

### 4.1 Index table

| index | columns | type | serves | reason |
|---|---|---|---|---|
| kv_store PK | key | PK (rowid table) | every settings read | direct point lookup |
| idx_thumb_lru | (domain, access_at) | composite | quota eviction sweep | ORDER BY access_at + SUM(bytes) in one pass |
| thumbnails PK | (domain,item_id,variant) | PK WITHOUT ROWID | put/get/upsert | write path is hot |
| idx_presign_expiry | expires_at | btree | housekeeping only | not on the read path (PK lookup) |
| idx_progress_recent | (user_id, updated_at DESC) | composite | continue-watching list | home page query |
| idx_media_title | (deleted, title) | composite | library list default sort | prefix filter on deleted first |
| idx_media_cat | (deleted, category_id) | composite | category filter | |
| idx_photos_taken | (deleted, taken_at DESC) | composite | vision timeline (default) | matches server sort |
| idx_photos_purge | purge_after (partial) | partial index | VIS-35 purge job | only rows with a value |
| idx_tracks_album | (album_id, deleted) | composite | album drill-down | |
| idx_books_title | (deleted, title) | composite | shelf list | |
| idx_outbox_pending | (pushed, id) | composite | push loop (500 batch) | old code had idx_outbox_pending(pushed) only |
| idx_outbox_entity | (entity, entity_id) | composite | dedup/resync checks | NEW |
| lobby idx_games_normalized / idx_items_external | (as hermit-db) | existing | identity merge / external lookup | kept verbatim |
| NEW idx_play_item | play_sessions(deleted, item_id) | composite | list_games subqueries (play_count/total_duration) | see 4.3 |
| NEW idx_play_started | play_sessions(deleted, started_at) | composite | recent_sessions + playtime_stats recent_days | |
| NEW idx_fav_game | favorites(game_id, user_id) | composite | list_games LEFT JOIN favorites | |

### 4.2 Query patterns (meta.db + domain views)

| scenario | SQL sketch | index | notes |
|---|---|---|---|
| resume position | `SELECT position_seconds,duration_seconds FROM playback_progress WHERE user_id=? AND domain='media' AND media_id=?` | PK | offline-first; fallback GET /api/playback/history |
| continue watching | `SELECT media_id,title,progress_ratio FROM playback_progress p JOIN media.items i ON i.id=p.media_id WHERE p.user_id=? AND p.completed=0 ORDER BY p.updated_at DESC LIMIT ?` | idx_progress_recent + idx_media_title | cross-DB join works because media.db is ATTACHed |
| thumbnail get | `SELECT file,bytes FROM thumbnails WHERE domain=? AND item_id=? AND variant=?` | PK | blob read from cache/thumbs |
| thumbnail put + access | `INSERT INTO thumbnails(...) VALUES(...) ON CONFLICT(domain,item_id,variant) DO UPDATE SET file=excluded.file,bytes=excluded.bytes,access_at=excluded.access_at` | PK | single upsert |
| quota evict | `SELECT id,file,bytes,(SELECT SUM(bytes) FROM thumbnails WHERE domain=?) FROM thumbnails WHERE domain=? ORDER BY access_at ASC` then delete oldest until under cap | idx_thumb_lru | run at startup + idle orchestrator tick |
| presign valid | `SELECT url,headers_json FROM presign_urls WHERE domain=? AND item_id=? AND purpose=? AND expires_at > ?` (now+60s margin) | PK | else re-request /api/media/{id}/play |
| unified search (COM-04) | `SELECT 'media' AS domain,id,title FROM media.items WHERE deleted=0 AND title LIKE ? UNION ALL SELECT 'lobby',id,title FROM lobby.items WHERE ... ORDER BY title LIMIT ?` | per-view title index | FTS5 deferred (arch-07 §7.4) |
| lobby list_games | hermit-db games_ui.rs:21-45 (unchanged SQL, parameterized) | new idx_play_item/idx_fav_game | see 4.3 |
| lobby playtime_stats | games_ui.rs:131-170 | idx_play_started | GROUP BY substr(started_at,1,10) needs the ISO format fix (db-03 #2) to be meaningful |

### 4.3 lobby query notes (from real code)

- `list_games` (games_ui.rs:21-45) does 3 correlated subqueries against `play_sessions`
  (MAX(started_at), COUNT(*), SUM(duration_secs)) plus LEFT JOIN favorites. Today
  play_sessions has NO index at all -> full scan per row. The three NEW indexes above are
  required before this query is used on a library with > 1k items.
- `recent_sessions` (profiles.rs:116-123) sorts by `started_at DESC` - only correct if all
  writers use ISO strings. Two writers do NOT (db-03 known-diffs #2/#3), so ordering is
  currently broken for rows written by `add_profile`/`add_source`.
- `playtime_stats` recent_days uses `substr(started_at,1,10)` - the same dependency.

---

## 5. Per-table migration source summary

| table | origin | source of truth | first version |
|---|---|---|---|
| kv_store | merge | media cfg + lobby app_settings + vision config.json | meta v1 |
| schema_version | new | migrator state | meta v1 |
| thumbnails / presign_urls | new | (no old index existed) | meta v1 |
| playback_progress | new | media /api/playback/* (network-only today) | meta v1 |
| reading_progress | new | book-plugin book_progress | meta v1 |
| media_items / media_categories / media_transcode_tasks | new | media-plugin schema + contract baseline | media v1 |
| photos / vision_* / annotations / recycle_bin columns | new | vision-plugin schema + Photo wire | vision v1 |
| tracks / music_* | new | music-plugin V1 | music v1 |
| books / bookmarks | new | book-plugin V1 | book v1 |
| lobby 14 tables | COPY | hermit-db 0001_init.sql | lobby v1 (=old user_version 6) |
| sync_outbox / sync_state | COPY+EXTEND | hermit-db 0001/0002/0003 | lobby v7 |

## 6. lobby specifics

- Table names, columns and CHECK constraints stay identical to hermit-db 0001~0006 (identity
  preservation for the F5 importer: copy the file, keep user_version, no table surgery).
- `app_settings` (hermit-db 0001:113) is kept for lobby-local scalars (server_url, lib_layout,
  emu_layout, remember_enabled, last_username - main.rs/db_actor.rs use these keys) but
  `sync_cursor` migrates to `sync_state`.
- `library_sources.device_id` is written as the constant `'self'` (library.rs:27, games_ui.rs:177).
  Kept as a column, but the new code writes a real per-install device id (see db-04 §5).
- `favorites`/`tags` gain a UNIQUE index on (user_id, game_id) / (user_id, name) in lobby v2
  (old schema has none; duplicate-favorite is possible today - games_ui.rs:69-94 does a
  SELECT-then-INSERT race).

## 7. Open items

| # | item |
|---|---|
| T1 | media projection table accepted or not (arch-06 asks explicitly) - if NO, delete §3.2 and keep network-only lists |
| T2 | FTS5 timing (only when a user library exceeds ~100k items; arch-07 §7.4) |
| T3 | whether `sync_outbox` should move to meta.db when a second domain (music/book sync) lands - currently lobby-only |
| T4 | vision thumbs are POSTed from client WIC previews (api_client.rs upload_thumb_source, /api/vision/photo/{id}/thumb-source); confirm the new presign path is GET /api/vision/photo/{id}/thumb and presign cache is used only for the full variant |

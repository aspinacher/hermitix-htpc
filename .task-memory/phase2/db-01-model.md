# db-01 Local Data Overall Model (meta.db + 5 domain DBs, r2d2 pool, lazy ATTACH)

> Author: 储海量 (data-model engineer), team fusion-refactor. Phase 2 deliverable 1/4.
> Inputs: .task-memory/phase1/{arch-02-target-arch.md §2.2-8, arch-05-selection.md §5.1,
> arch-08-contract-conflicts.md §8.1-8.2, arch-04-migration.md §4.3-S3, arch-01-diagnosis.md §1.2-4/§1.3-T4}.docs/架构设计/代码结构.md §2.3, docs/接入指南/新域接入.md step 8.
> Real old-code evidence: 备份/旧项目-20261127/hermitix-media/client/desktop/pc-windows/src/cache.rs (101 lines),
> 备份/旧项目-20261127/hermitix-vision/client/desktop/pc-windows/src/{cache.rs,config.rs}, 备份/旧项目-20261127/hermitix-lobby/crates/hermit-db/*
> (824 lines + 6 migration files), hermitix-htpc-server/plugins/*/db/migration/V1__*.sql.
> NOTE ON LANGUAGE: this file is written in pure ASCII (English) per the team-lead gateway
> instruction to avoid transfer corruption. Table/column names are ASCII by design; Chinese
> business terms are rendered in English. A Chinese edition can be produced on request.

---

## 0. Decision summary (5 rulings)

| # | Decision | Basis |
|---|---|---|
| D1 | 6 physical SQLite files per profile: `meta.db` + `media.db/vision.db/music.db/book.db/lobby.db`. Startup opens ONLY `meta.db`; domain DBs are lazily ATTACHed at Domain::init. | arch-02 §2.2-8 explicitly corrects docs 代码结构.md "CachePool(ATTACH 5 域 schema)": "startup ATTACHing 5 DBs contradicts cold-start <3s / first-domain <300ms". |
| D2 | One r2d2 pool (`r2d2` 0.8 + `r2d2_sqlite` 0.23) owned by hermitix-cache; rusqlite 0.29 **bundled**. Domain DBs are reached through ATTACH on the same pooled connection, NOT through separate connections. | arch-05 §5.1 (rusqlite/r2d2 main line, sqlx 全栈统一 rejected; bundled removes system SQLite dependency for MSI packaging); 新域接入.md step 8 prescribes `ATTACH DATABASE 'xxx.db' AS xxx` and requires unified search to `JOIN xxx.items`. |
| D3 | Every domain DB MUST expose a view/table named `items` with a fixed column contract, so COM-04 unified search and COM-11 home can aggregate without domain coupling. | 新域接入.md step 8 ("统一搜索能 JOIN xxx.items"); pm-04 §2 COM-04/COM-11 cross-domain contracts. |
| D4 | `meta.db` is the only cross-domain store: KV settings, thumbnail index+quota, presigned-URL cache, playback/reading progress projections, schema version. It stays small (target < 1 MB of rows for 10k items) because it is opened on every startup. | Cold-start budget (arch-06 NFR row 2); media has no local items table today (arch-06 row 3, item "media 冷缓存下列表依赖网络"). |
| D5 | SQLite pragma baseline per connection: `journal_mode=WAL`, `synchronous=NORMAL`, `foreign_keys=ON`, `busy_timeout=5000`. No DB-file encryption in P0 (docs 架构设计.md §9 row 本地数据: "SQLite WAL 模式，无加密"); tokens live OUTSIDE the DB in `tokens.json` 0600. | docs 架构设计.md §9; arch-05 §5.1 凭据存储 row (tokens.json 0600 + Windows DPAPI Phase 2). |

### 0.1 Why ATTACH instead of 5 separate connections

- COM-04 unified search needs `SELECT ... FROM media.items UNION ALL SELECT ... FROM lobby.items ...`
  in ONE statement/one transaction. With separate connections this becomes N queries + in-process
  merge (acceptable), but the docs onboarding guide and the target design already assume ATTACH.
- One WAL writer per file, one lock domain: ATTACH keeps a single `busy_timeout` policy and one
  transaction boundary (e.g. "scan result + thumbnail index rows" committed atomically).
- Cost: ATTACH is a file-open + schema read (microseconds), NOT a migration. Migrations of a
  domain DB run only on first init of that domain (`DomainInstance::init`), i.e. inside the
  300ms first-domain budget, and only when `user_version` is behind.
- Constraint that must be coded: ATTACH is connection-scoped state. An r2d2 pool hands out
  arbitrary connections, so the pool's connection initializer (or `with_conn` wrapper) must
  ATTACH every domain DB that has already been initialized. `DETACH` is NOT called on domain
  shutdown (keeping files open is cheap; closing them risks `ATTACH` churn on 100x domain
  switches, arch-06 NFR row 4).
  DECISION: once a domain DB is attached in a pooled connection it stays attached for the
  process lifetime; the "lazy" part is *when we first attach* (domain init), not
  attach/detach churn. This is the only variant that keeps domain switch < 500ms measurable.

---

## 1. Entities and relationships (conceptual model)

### 1.1 Entity list

| Entity | Owner DB | Purpose | Key attributes |
|---|---|---|---|
| `kv_store` | meta.db | Generic profile-scoped key/value (server url, last username, UI prefs, migration markers, per-entity sync cursors) | key, value, updated_at |
| `schema_version` | meta.db | Migrator state (`user_version` pragma mirrored as a readable row) | db_name, version, applied_at |
| `thumbnails` | meta.db | Thumbnail index + LRU bookkeeping + quota accounting | domain, item_id, variant, file, bytes, access_at |
| `presign_urls` | meta.db | Cached presigned play/direct URLs + proxy URLs with expiry | domain, item_id, purpose, url, expires_at |
| `playback_progress` | meta.db | Client projection of server playback (media/music/vision) | user_id, domain, media_id, position_secs, dirty |
| `reading_progress` | meta.db | Client projection of server book progress (cfi) | user_id, book_id, cfi, percent, dirty |
| `bookmarks` | book.db | Local bookmarks incl. cfi + intro/outro markers | user_id, book_id, cfi, kind |
| `media.items` (view over `media_items`) | media.db | Media library projection (currently network-only) | id, title, category_id, duration, cover |
| `media.categories` / `media.transcode_tasks` | media.db | Category tree projection; transcode task projection | id/parent/name; task_id/media_id/status |
| `vision.items` (view over `photos`) | vision.db | Timeline projection incl. server aggregate columns | id, taken_at, thumb_key, categories_csv, anno_count, tags_csv |
| `vision.categories/albums/tags/photo_tags/annotations/recycle_bin` | vision.db | Album/category/tag/annotation/recycle (VIS-35, 30-day purge) | ... |
| `music.items` (view over `tracks`) | music.db | Track/album/artist projection + favorites + playlists | id, album_id, object_key, duration_secs |
| `book.items` (view over `books`) | book.db | Book projection | id, title, format, object_key, cover |
| `lobby.games/library_items/game_identities/rom_files/library_sources/emulator_profiles/core_mappings/play_sessions/favorites/tags/game_tags/metadata_cache/scan_jobs/package_installations/sync_conflicts` | lobby.db | Direct port of hermit-db 0001_init.sql + 0002~0006 ALTERs (kept 1:1 for migration safety) | see db-02 §6 |
| `sync_outbox` (lobby.db now; generic shape) | lobby.db | Local write-ahead log pushed to server /api/sync/push | entity, entity_id, op, payload, version, updated_at, pushed |
| `sync_state` (lobby.db now) | lobby.db | Pull cursor + per-entity LWW high-water marks | entity, cursor, last_pull_at |

### 1.2 Relationships (cardinality)

| Relationship | Cardinality | Note |
|---|---|---|
| profile 1 --- 1 profile_dir (filesystem) | 1:1 | Physical isolation; see db-04 |
| meta.db 1 --- 1 profile_dir | 1:1 | Exactly one meta.db per profile |
| domain_db 1 --- N thumbnails | 1:N | thumbnail index rows are domain-scoped by the `domain` column |
| media_items N --- 1 categories | N:1 | category binding projection (server is source of truth) |
| media_items 1 --- 0..1 playback_progress | 1:0..1 | PK (user_id, domain, media_id) |
| games 1 --- N game_identities | 1:N | identity by (source_type, external_id) UNIQUE, not by path (hermit-db 0001_init.sql header comment) |
| library_sources 1 --- N library_items | 1:N | ON DELETE CASCADE |
| library_items 1 --- N rom_files | 1:N | UNIQUE(item_id, uri); heuristic dedup by normalized_title |
| library_items 1 --- N play_sessions | 1:N | local-only stats feed (NOT synced; server has no table) |
| tags N --- N games (via game_tags) | N:N | PK (game_id, tag_id) |
| emulator_profiles 1 --- N core_mappings | 1:N | UNIQUE(profile_id, board) |
| books 1 --- N reading_progress/bookmarks | 1:N | server book_progress UNIQUE (user_id, book_id) |
| sync_outbox N --- 1 sync_state (per entity) | N:1 | outbox is per-device push log; cursor is per-user pull state |

### 1.3 ER sketch (Mermaid)

```mermaid
erDiagram
    PROFILE ||--o| META_DB : owns
    PROFILE ||--o{ DOMAIN_DB : owns
    DOMAIN_DB ||--o{ ITEMS_VIEW : exposes
    ITEMS_VIEW ||--o{ THUMBNAILS : indexed_by
    ITEMS_VIEW ||--o{ PRESIGN_URLS : cached_url
    MEDIA_ITEMS ||--o| PLAYBACK_PROGRESS : position
    BOOKS ||--o{ READING_PROGRESS : cfi
    BOOKS ||--o{ BOOKMARKS : cfi
    GAMES ||--o{ GAME_IDENTITIES : identity
    LIBRARY_SOURCES ||--o{ LIBRARY_ITEMS : contains
    LIBRARY_ITEMS ||--o{ ROM_FILES : files
    LIBRARY_ITEMS ||--o{ PLAY_SESSIONS : stats
    TAGS ||--o{ GAME_TAGS : links
    GAMES ||--o{ GAME_TAGS : links
    EMU_PROFILES ||--o{ CORE_MAPPINGS : board
    SYNC_OUTBOX }o--|| SYNC_STATE : cursor
    SYNC_CONFLICITS }o--|| SYNC_OUTBOX : conflicts
```

(Plain-text fallback: PROFILE 1:1 META_DB, 1:N DOMAIN_DB; each DOMAIN_DB exposes an
`items` view; thumbnails/presign/progress are keyed by (domain, item_id); lobby keeps the
hermit-db 0001 graph verbatim; outbox/state/conflicts implement LOB-27.)

---

## 2. Logical model (summary; full field lists in db-02)

Rules applied to every table: (a) `created_at` + `updated_at` NOT NULL on every table;
(b) deletes are soft by default (`deleted` 0/1 or `deleted_at`), hard delete only for
cache rows and for rows whose absence is semantically required
(hermit-db emulator_profiles delete is hard-delete today - kept, see db-03 known-diffs #7);
(c) TEXT ISO-8601 UTC with millisecond precision is the single time format
(`2026-11-18T00:00:00.000Z`) - this replaces the two broken formats found in the old code
(db-03 known-diffs #2/#3); (d) JSON is used only for payload/aggregate columns that are
never a filter target (aggregates like vision `categories_csv`, lobby `library_sources.config`,
outbox `payload`); every field that is queried/sorted gets a real column.

| Logical entity | PK | Notable constraints |
|---|---|---|
| kv_store | (key) | value TEXT NOT NULL |
| thumbnails | (domain, item_id, variant) | bytes > 0; access_at NOT NULL |
| presign_urls | (domain, item_id, purpose) | expires_at NOT NULL, checked before use |
| playback_progress | (user_id, domain, media_id) | dirty flag for unsent heartbeat |
| reading_progress | (user_id, book_id) | cfi TEXT (<=500 bytes like server `position`) |
| media.items | (id) | soft delete; title NOT NULL |
| vision.items | (id) | soft delete; taken_at index for timeline |
| music.items | (id) | soft delete |
| book.items | (id) | soft delete |
| lobby.games | (id) | version/updated_at NOT NULL; deleted soft |
| sync_outbox | (id AUTOINCREMENT) | op CHECK in (upsert, delete); pushed 0/1 |

---

## 3. Physical model and indexes

### 3.1 Per-profile file layout

```
%LOCALAPPDATA%\hermitix-htpc\
├── profiles\<name>\
│   ├── config.toml                 # ConfigStore (toml + watch<u32>), versioned, see db-03
│   ├── tokens.json                 # 0600; access+refresh only; Phase2 DPAPI (db-04)
│   ├── panic.log                   # core::panic (vision impl)
│   ├── app.log (+.old)             # tracing sink, rotate at 5MB/1 generation (media library.rs pattern)
│   ├── db\
│   │   ├── meta.db                 # opened at startup (Phase 0)
│   │   ├── meta.db-wal / -shm      # WAL sidecars, same ACL
│   │   ├── media.db                # lazy ATTACH at media domain init
│   │   ├── vision.db  music.db  book.db  lobby.db
│   └── cache\
│       ├── thumbs\<domain>\<item_id>\<variant>.bin   # thumbnail blobs (index rows in meta.thumbnails)
│       ├── downloads\             # net::download engine partials (MED-22/BOO-25)
│       └── preview\               # vision WIC-converted jpeg preview staging
```

Why `meta.db` for the thumbnail INDEX but files for the BLOB: the old vision cache
(`%LOCALAPPDATA%\hermitix-vision-thumbs\<id>.bin`, cache.rs:6-17,80-86) is a flat directory
with mtime-based cap (cache.rs:20-52) and an orphan sweep keyed by photo ids
(cache.rs:55-78, incl. the `:f`/`:t` quality-suffix self-review note). Keeping blobs on disk
and the index/LRU in SQLite gives us: quota arithmetic in one query, `access_at` LRU
(replacing mtime, which is wrong for a read cache), and one place to enforce retention.

### 3.2 CachePool API surface (hermitix-cache, ~1.0k lines per 代码结构.md §1.2)

```rust
pub struct CachePool { inner: Pool<SqliteConnectionManager>, profile: Profile, attached: RwLock<HashSet<DomainId>> }
impl CachePool {
    pub fn open(profile: &Profile) -> Result<Self>;            // opens meta.db ONLY, runs meta migrations
    pub fn attach_domain(&self, d: DomainId) -> Result<()>;     // ATTACH + run domain migrations (first time)
    pub fn conn(&self) -> PooledConnection<...>;                // ATTACHes all known domain DBs on checkout
    pub fn query(&self, sql, params) -> Result<Vec<Row>>;       // measurement/timing span
    pub fn metadata(&self) -> MetadataCache;                    // kv_store facade (TTL-aware)
    pub fn thumbnails(&self) -> ThumbnailCache;                 // quota + LRU (access_at)
    pub fn presign(&self) -> PresignCache;                      // expires_at-aware
}
```
- `attach_domain` is idempotent and safe to call from any domain thread (mutex + per-connection ATTACH).
- Migrations never run on the GTK main thread: `attach_domain` is called from the domain's
  init synchronous shell, but the actual DDL application runs in `spawn_blocking` and the
  domain waits on it (bounded: measured DDL is only executed when `user_version` is behind,
  see db-03 §1).
- Guard rails: r2d2 `max_size=4`, `min_idle=1`, `connection_timeout=2s` (never block the
  first frame), `test_on_check_out=false` (rusqlite errors surface naturally), WAL + busy_timeout 5000.

### 3.3 Module map (docs 代码结构.md §2.3 -> this design -> old-code provenance)

| hermitix-cache module | Responsibility | Source of truth (old code) |
|---|---|---|
| `pool.rs` | CachePool, r2d2 pool, lazy ATTACH, pragma baseline | media/cache.rs open() (26-31) upgraded to pooled; vision cache.rs thumb_dir() |
| `migration.rs` | SchemaMigrator: `migrate_vN` function table, `user_version` as state, idempotent, one-directional | hermit-db migrations/sqlite/0001..0006 (6 files) + sqlx migrate! replaced by our own versioned runner (db-03 §1) |
| `metadata.rs` | KV + TTL metadata cache (server metadata, scrape payloads) | media/cache.rs set_pref/get_pref (85-101) generalized; lobby `app_settings` (hermit-db lib.rs:19-37) |
| `thumbnail.rs` | ThumbnailCache: index, quota, LRU by access_at, orphan sweep | vision/cache.rs enforce_cap/retain_only/get/put (19-87) |
| `presign.rs` | Presigned URL cache with expiry + refresh margin | media/api_client.rs PlayResponse {url, proxy_url, expires_at, transcode_available} (11-18) |
| `progress.rs` | playback/reading progress projection + dirty queue | media/api_client.rs record_playback/get_resume_position/get_playback_history (79-161) |

Domain-side adapter (NOT in hermitix-cache, per R2/R3 dependency rules): each domain crate
owns `src/cache.rs` that talks to the pool via SQL and the typed facades above
(docs 代码结构.md §2.3 shows `crates/hermitix-vision/src/cache.rs` as "域缓存访问（经 CachePool 的 vision schema + ATTACH）").

### 3.4 Index strategy overview (full table in db-02 §3)

- Every `items` view has a covering index for its default list query (title sort or taken_at sort).
- `thumbnails`: UNIQUE(domain,item_id,variant) for write-path upsert; INDEX(access_at) for LRU eviction.
- `presign_urls`: PK(domain,item_id,purpose); INDEX(expires_at) for a cheap housekeeping sweep.
- `playback_progress`: PK(user_id,domain,media_id); INDEX(user_id, updated_at DESC) for "continue watching".
- lobby: keep hermit-db's existing indexes (idx_games_normalized, idx_items_external, idx_outbox_pending)
  and ADD the missing ones identified in db-02 §6.4 (list_games subqueries, playtime_stats GROUP BY).

---

## 4. High-frequency queries and optimization

| Query scenario | Path | Optimization |
|---|---|---|
| Cold start: read profile settings | meta.db kv_store, single indexed PK read | meta.db opened at Phase 0; 0 ATTACHes; < 5 ms |
| First domain init (<300ms) | `attach_domain` (ATTACH + version check) | migrations only when behind; DDL in spawn_blocking |
| Domain switch (<500ms) | no DB work at all (pools already attached) | do NOT DETACH on shutdown |
| Media library list (first paint from cache) | `media.items ORDER BY title LIMIT n` | covering index; projection rows written by the refresh task |
| Vision timeline | `vision.items ORDER BY taken_at DESC` | index on (deleted, taken_at DESC); aggregate columns stored denormalized (categories_csv/anno_count/tags_csv - old server wire already sends them) |
| Unified search (COM-04) | `... FROM media.items UNION ALL ... FROM lobby.items ... WHERE title LIKE ?` | LIKE with prefix push-down; FTS5 is the documented next step when > 100k items (arch-07 §7.4 row "单用户媒体库 > 10 万项" => 3~5 人日) - not in P0 |
| Continue watching/reading (COM-11) | `playback_progress`/`reading_progress` by user, updated_at DESC | dirty rows first, then fallback to server history (old media client only reads server history, api_client.rs:116-161) |
| Thumbnail quota eviction | `SELECT ... FROM thumbnails WHERE domain=? ORDER BY access_at ASC` + running SUM | access_at LRU (not mtime); batched delete of blobs + rows in one tx |
| Presign reuse | PK lookup + `expires_at > now + margin` | margin = 60s default; proxy_url kept for HLS (Authorization-required) |
| lobby list_games | hermit-db games_ui.rs:21-45 (JOIN + 3 correlated subqueries) | add composite index (db-02 §6.4); also parameterize the SQL (db-03 known-diffs #4) |
| lobby playtime_stats | games_ui.rs:131-170 (GROUP BY item / substr(started_at,1,10)) | index on play_sessions(item_id, deleted) and (deleted, started_at) |

Full per-query SQL text + index list: db-02 §3.4/§6.4.

---

## 5. Migration and evolution (summary - details in db-03)

- SchemaMigrator owns `user_version` per DB file; `migrate_vN` are pure functions
  (conn) -> Result<()>; forward-only; destructive changes split into
  add-column -> backfill -> switch-read -> drop-old across >= 2 releases.
- Coexistence period: the new client writes ONLY `profiles/<name>/`; old client DBs are opened
  read-only (or copied with `VACUUM INTO`) and never written back. Import marker in kv_store.
- F5 first-run importer mapping table + the lobby hermit-db sqlx->rusqlite plan: db-03 §3/§4.

## 6. AI scenario storage (not applicable in P0)

No vector store / embedding table in P0: the product has no local semantic-search feature in
M0~M6 scope (pm-02 §4 Out of Scope; hermitix-learn excluded). DESIGN RESERVATION only, so the
model does not need rework later: `meta.db` keeps a reserved namespace `ai:*` in kv_store, and
`items` views expose `search_blob` (title+subtitle+tags) so any future FTS5/vector join has a
single stable source. If a future phase adds a vector store, preferred shape is a separate
`vectors.db` (NOT meta.db) with `(item_ref PK, domain, item_id, embedding BLOB, model_id,
created_at)` and an `embedding_models` registry table for version management; do not store
embeddings inside domain DBs (keeps domain crates rusqlite-only and unchanged).

## 7. Security and compliance (summary - details in db-04)

- tokens.json 0600, never in any DB (fixes media/cache.rs:54-75 plaintext `cfg.last_token`).
- DB files: WAL, no encryption P0; Windows ACL restricted to the interactive user + SYSTEM.
- Parental-control filtering (COM-12) is a query-layer hook, NOT a separate DB: each domain
  `items` view takes `parental_profile` into account via a filter function in the domain crate.

## 8. Open items

| # | Item | Why it matters |
|---|---|---|
| T1 | Whether to give media a local `items` projection at all (arch-06 row 3 asks this explicitly) | this design says YES (cheap, fixes cold first paint); PM/architect to confirm the acceptance口径 (壳 300ms vs 数据) |
| T2 | ATTACH vs separate-connection trade-off needs a spike measurement in W0 (attach cost on 3 concurrent profiles) | our decision is ATTACH; if it proves problematic, fallback is N pools + in-process UNION (COM-04 code cost rises) |
| T3 | service type constant (already ruled: `_hermitix._tcp.local.` in arch-08 §8.3) | only affects discovery, not DB |

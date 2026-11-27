# db-03 Migration and Import Strategy

> Author: 储海量 (data-model engineer), team fusion-refactor. Phase 2 deliverable 3/4.
> Companions: db-01-model.md (layout/pool), db-02-schema-ddl.md (tables/indexes).
> ASCII per lead gateway rule. Target tables below are the ones fixed in db-02.

## 0. Two premise corrections (evidence-based, please align)

1. There is no single "unified hermitix.db". db-01 ruling D1: **6 files per profile**
   (meta.db + media/vision/music/book/lobby.db), startup opens only meta.db, domain DBs are
   lazily ATTACHed (arch-02 §2.2-8 explicitly overrides docs 代码结构.md "CachePool(ATTACH 5 域 schema)").
   This doc therefore migrates INTO 6 files; snapshots/backups are per-file, not one .bak.
2. "arch-05 已裁定便携 ZIP 优先" is the opposite of the ruling. arch-05 §5.1 打包 row:
   "被否备选：便携 ZIP 优先——自动更新/签名/渠道管理全要重建，且多 Profile 的 %LOCALAPPDATA% 布局在
   便携模式下更难保证一致". The distribution channel stays MSI/AppInstaller. ZIP is used below
   ONLY as an export/backup/restore artifact, never as an install channel.

## 1. Migration object inventory (old client -> new tables)

All imports are idempotent and keyed by server id; nothing is re-generated client-side except
lobby local-only rows (scan/play stats), which keep their existing ids verbatim.

| domain | old client local data (real path) | source fields | target (db-02) | mode |
|---|---|---|---|---|
| media | %LOCALAPPDATA%\hermitix-media\cache.db `cfg` KV (cache.rs:5,36-39) | last_server, last_token, generic prefs | meta.kv_store(net.server_url, import.media.*) ; token -> profiles/<p>/tokens.json (0600), NEVER into a DB | file import (read-only) |
| media | network GET /api/playback/history (api_client.rs:141-161) | itemId, positionSeconds, durationSeconds | meta.playback_progress(user_id, domain='media', media_id, position_seconds, duration_seconds, dirty=0) | server import |
| media | network GET /api/media (list rows) | id, titleRaw, objectKey, fileSize, duration, width, height (library.rs MediaItem:38-49) | media.media_items (+ media.transcode_tasks from /api/transcode) | server import |
| vision | %LOCALAPPDATA%\hermitix-vision\config.json (config.rs:12-14) | lang, theme, keymap | meta.kv_store(ui.lang/ui.theme) + config.toml section | file import |
| vision | %LOCALAPPDATA%\hermitix-vision-thumbs\*.bin (cache.rs:6-17,80-86) | file bytes, mtime | profiles/<p>/cache/thumbs/vision/<id>/<variant>.bin + meta.thumbnails row (access_at := file mtime as initial LRU clock) | file copy + index backfill |
| vision | network /api/vision/photos + categories + albums + tags | id, thumbKey, takenAt, categoriesCsv, annoCount, tagsCsv | vision.photos/vision_categories/vision_albums/vision_tags/photo_tags | server import |
| music | (no old client; music-plugin only) - server V1 tables | track/album/artist/playlist/favorite | music.tracks/music_albums/music_artists/music_playlists/music_playlist_tracks | server import (beta) |
| book | (no old client; book-plugin only) | book, book_progress(user_id,book_id,position=cfi,percent,updated_at) | book.books + meta.reading_progress(cfi,percent) | server import (beta) |
| lobby | %APPDATA%\hermitix-lobby\hermit.db (main.rs default_db_path) | app_settings: server_url, last_username, remember_enabled, lib_layout, emu_layout; whole games/library_items/library_sources/rom_files/emulator_profiles/core_mappings/favorites/tags/game_tags/play_sessions/metadata_cache/scan_jobs/package_installations | lobby.* 1:1 (db-02 §3.6) + meta.kv_store(net.server_url) | file copy (VACUUM INTO) + column/value remap |
| lobby | OS keyring service "hermitix-lobby" key "access_token" (hermit-platform lib.rs:85-94; used by main.rs/admin_page.rs) | access token | profiles/<p>/tokens.json; keyring service MUST become profile-scoped, else dad/kid/mom collide (see db-04 §5) | OS credential read (one-time) |
| lobby | %APPDATA%\hermitix-lobby\theme.txt (theme.rs) | dark/light/ocean | config.toml ui.theme | file import |

Notes on the three mandated data classes:
- PROGRESS: media had NO local progress store (network-only, api_client.rs:79-161) -> new
  meta.playback_progress becomes the local projection (fixes offline continue-watching).
  book progress maps to meta.reading_progress (cfi = server `position VARCHAR(500)`).
- FAVORITE: only lobby has a local favorites table (0002_sync.sql:6-12); vision has none
  (vision-plugin V1~V6 has album/tag but no favorite - grep evidence); music_favorite is
  server-side and folds into music.tracks.favorite. So favorites are per-domain, no cross-domain
  favorite table is introduced.
- PLAYLIST: only music (server music_playlist/music_playlist_track) -> music.music_playlists.
  lobby/vision/media have no playlist concept in either client or server schema.

## 2. Migration mechanism (versioned, dry-run capable, idempotent)

- State: PRAGMA user_version per DB file + a readable mirror row in meta.schema_version
  (db_name, version, applied_at, note).
- Ledger: `migration_ledger(id, db_name, from_version, to_version, source_client, started_at,
  finished_at, rows_affected, status in (ok|dry-run|failed|rolled-back), detail)` - written for
  EVERY migration and import run, so an operator can answer "who moved what, when, how many".
- Migrator: ordered table of `fn(&Connection, ctx) -> Result<u64>` returning rows affected;
  each step runs inside one transaction; `user_version` only advances inside that transaction.
- Dry-run: `--migrate-dry-run` opens the prepared snapshot, runs all steps inside a rolled-back
  transaction (SQLite SAVEPOINT), and reports the row counts it WOULD have touched. Zero writes.
- Idempotency: every step is re-runnable - DDL uses IF NOT EXISTS, backfills use
  `INSERT ... ON CONFLICT DO UPDATE`/`DO NOTHING` keyed by natural keys, no destructive step
  without a marker row. Re-running a completed migration is a no-op returning rows=0.
- Forward-only: no destructive change in a single release. Rename/drop are split:
  add column -> backfill -> switch reads -> drop next release (this is exactly how
  hermit-db 0004 did `system->system_name`, which we keep as precedent).

## 3. Import channels

| channel | mechanism | used for |
|---|---|---|
| A. Server import (default) | reqwest 0.12 async via hermitix-net ApiClient (envelope {code,data,message}), paged with the same limit=500/limit=50 patterns the old clients used; background at IoPriorityGuard::low() + TokenBucket | media/vision/music/book lists, playback history, book progress, catalog/templates |
| B. Old-client file import (F5, first run) | read-only open of the old files (or `VACUUM INTO` a copy for lobby's hermit.db so we never write the old file), then the mapping in §1 | media cfg, vision config/thumbs, lobby hermit.db/theme.txt |
| C. QR pair login (NOT a config-import channel) | existing pair flow (media/auth.rs:10-60; media/qr.rs) -> tokens.json | credentials only; it grants the token that channel A then uses |
| D. ZIP export/restore (backup only) | zip of profiles/<name>/{db,cache} + manifest.json with per-file sha256 + row counts; restore path validates the manifest before replacing | disaster recovery / moving a profile to another PC |

Channel B and D both write ONLY into profiles/<name>/ of the new client. The old clients keep
writing their own legacy directories through the coexistence window (arch-04 §4.2 数据隔离).

## 4. Verification, reconciliation, rollback

- Row reconciliation: for each imported table compare `SELECT COUNT(*)` old vs new
  (for file imports; from the paged API for channel A) and record the numbers in
  migration_ledger. Tolerance is 0 for id-keyed tables; lobby tables allow a documented
  delta only for `play_sessions`/`scan_jobs` (historical timestamp defects, §6 #2/#3).
- Spot-check hashes: for a sample of 50 rows (or all rows if < 50) compute a stable hash of
  the projected tuple and compare old vs new; mismatch aborts that table's step (transaction
  rollback) and the table is retried later without blocking other domains.
- Snapshot before any write: per-file copy of the 6 DBs + cache dir listing to
  `profiles/<name>/db/snapshot-<ts>/` (or `VACUUM INTO` for a compact copy). Restoring = copy
  back + set `import.failed` marker so the next launch re-runs the wizard.
- Rollback gates aligned with arch-04 §4.5: gate 1 (code check/test/tag) and gate 2 (feature
  parity smoke + old-repo freeze). If a domain's import or rewrite fails its gate, the domain
  is cut from the release (features flag, ADR-007) and users stay on the old client for that
  domain - the DB never blocks the whole release.

## 5. First-run wizard UX (detection -> confirm -> background -> report)

1. Detect (Phase 0, before first paint): scan the known legacy locations (table in §1) and
   record presence in meta.kv_store(import.detect.<client>=found|missing). Cost: a handful of
   stat() calls; no DB open of old files yet.
2. Ask: one dialog listing what was found (server url, username, N games, N thumbs) with a
   "skip" option; default = migrate. Must not block the 3s cold-start budget - it is shown
   after the shell is interactive (the domain renders an empty state meanwhile).
3. Migrate: background task per source client, IoPriorityGuard::low(), progress via UiMsg;
   each client independent (a lobby failure does not abort media/vision).
4. Report: summary page (rows per table, thumbs copied, tokens migrated yes/no) + a
   "open log" link (tracing). On failure: keep the snapshot, offer retry / reset / continue
   without import.

## 6. lobby hermit-db sqlx 0.8 -> rusqlite (arch-08 §8.2 two-step ruling)

RULING (must be honored): target state stays rusqlite/r2d2; FIRST RELEASE of hermitix-lobby
keeps sqlx as the implementation behind a domain-local `trait LobbyDb`; the rusqlite rewrite is
a W4+ backlog item, NOT release-blocking, with hermit-db's 5 existing test files
(games_ui_test / steam_items_test / tags_test / local_cover_test / stats_test) as the red line.
Rationale: 功能不回归优先 (pm-04 R3 兜底) + the sync protocol is already broken (§6.4), so a
simultaneous rewrite would mix two risks.

6.1 Trait boundary (in hermitix-lobby, e.g. src/db/mod.rs): synchronous methods, because
rusqlite 0.29 has no async API and lobby already runs a db_actor thread (apps/desktop/src/db_actor.rs).
Method groups mirror hermit-db's modules: settings (get/set), library (add/list/delete source,
apply_scan, source_game_counts), games_ui (list_games, sessions_for_item, toggle_favorite,
game_count, find_item_id_by_rom_path, playtime_stats, ensure_steam_source, upsert_steam_game,
rom_path_for_item, get_game_profile, list_uploadable_games, tags x6, set_game_tags, game_tag_map,
local cover helpers), profiles (list/add/update/delete profile, start/end session,
recent_sessions), conflicts (list/delete), sync (enqueue, collect_outbox, mark_pushed,
read_cursor, apply_and_save, request_resync). The sqlx implementation is adapted with a small
block_on shim on the actor thread (transitional debt, removed with the rusqlite impl).

6.2 SQL text porting steps: (1) copy the 6 migration .sql files verbatim (no edit - identity
preservation for F5); (2) copy each SELECT/INSERT/UPDATE statement string unchanged; (3) replace
`.bind()` chains with rusqlite `params![...]` in the same order; (4) replace `query_as` +
`#[derive(FromRow)]` with explicit `row.get::<_,T>(i)` mapping and hand-written structs;
(5) replace `pool.begin()` with `Connection` transaction + savepoint where the old code used a
tx (set_game_tags, games_ui.rs:367-379); (6) replace error type sqlx::Error with our domain error;
(7) move WAL/busy_timeout pragmas into the pool initializer (library.rs:16-21).

6.3 Non-mechanical checklist (the "90% is mechanical" caveat - these are the 10%+):
  #1 SourceRow.id is i64 (library.rs:12) but the DDL PK is TEXT (0001_init.sql:26-34) -> decode
     mismatch; port to String.
  #2 profiles.rs:125-127 and library.rs:210-212 `now()` write `format!("{:?}", Duration)` into
     created_at/updated_at - not a timestamp at all; data fix + ISO everywhere (db-02 §1-3).
  #3 push.rs:7-13 now_millis() writes epoch-millis into the SAME updated_at column that
     games_ui.rs writes ISO into -> two formats per table, breaks ORDER BY and LWW compare.
  #4 games_ui.rs:42-43 builds SQL with format! (source_filter, limit) -> parameterize.
  #5 push.rs:15-18 json_esc() hand-rolls JSON escaping (no control chars) -> serde_json.
  #6 sync wire protocol mismatch (see 6.4) - blocks all sync, not just porting.
  #7 emulator_profiles deletes are hard deletes while the list filters is_template=0 only
     (profiles.rs:17-23) - synced tombstones then vanish; decide soft-delete + list filter.
  #8 push_http hard-codes device_id="desktop" (lib.rs:271) -> per-install device id.
  #9 outbox has no retry budget: rows that are neither accepted nor conflicted (e.g. unknown
     entity) stay pushed=0 forever and consume the 500-row batch each cycle -> add
     attempts/last_error (db-02 §3.6) + a dead-letter state.
  #10 apply_change swallows single-entity errors (`let _ =`, lib.rs:351-375) -> count them and
     surface in the conflict center instead of silent data loss.
  #11 library_sources.device_id is the constant 'self' (library.rs:27; games_ui.rs:177).
  #12 favorites/tags lack UNIQUE(user_id, game_id)/(user_id, name) -> add (db-02 §6).
  #13 run_migrations races with callers that pre-create schema (dual_device.rs:63-66 comment;
     lib.rs:110-122) -> our SchemaMigrator lock makes this moot.

6.4 SYNC PROTOCOL DEFECT (S1, must be resolved before LOB-27 can be claimed):
- Old lobby server (备份/旧项目-20261127/hermitix-lobby/server/.../SyncRoutes.java) returns
  {accepted, conflicts, nextCursor} with PLURAL entities {games, favorites, game_tags,
  emulator_profiles, tags, play_sessions, emulator_profile_templates} (SyncService.java
  applyOne switch) - this is what hermit-sync expects (lib.rs:27-48) and what
  contracts/openapi.json documents (ChangeDto{entity,id,op,payload,updatedAt,version,force},
  PushResponse{accepted,conflicts,nextCursor}, PullResponse{changes,nextCursor,hasMore}).
- The unified server (hermitix-htpc-server/plugins/lobby/.../LobbySyncService.java:49) accepts
  SINGULAR {game, favorite, tag, game_tag, emulator_profile}, reads `entity_id` (not `id`),
  returns {applied, rejected, rejects}, and pull returns {entities, cursor} - i.e. the client
  cannot even deserialize the response (missing field `accepted`), and every push is rejected
  as "unknown entity: games".
=> LOB-27 "sync" is currently non-functional against the unified server; the only test
(dual_device.rs) self-skips when the server is unreachable, so CI never caught this.
Options (needs backend + PM decision): (a) server restores the frozen client wire
(lobby-contract-baseline.txt already lists /api/sync/push+pull; the old impl is the reference);
(b) client adapter maps singular<->plural + both response shapes, guarded by a feature flag
(arch-07 §7.2 兜底 pattern). DB-side we already make this absorbable: outbox keeps a LOCAL entity
name and the mapping lives in net, and apply_change is a single table-driven dispatcher.

6.5 Verification method for the port: (1) land the 5 hermit-db test files as the red line first
(arch-08 §8.2-3); (2) golden-fixture differential test - run the N read queries
(list_games/playtime_stats/tags_for_game/game_tag_map/recent_sessions/source list) against a
fixture lobby.db on both implementations and diff the JSON; (3) round-trip sync test with a
local stub server that speaks the CLIENT wire (§6.4 option a) - enables dual_device.rs; (4) only
then swap the trait impl. Fallback: keep sqlx (already the ruling) - no functional regression.

## 7. Open items

| # | item |
|---|---|
| T1 | sync wire ruling (server vs client) - blocks LOB-27 and the port's step (3) |
| T2 | whether tokens should keep using the OS keyring (lobby today) or move to tokens.json 0600 + DPAPI - affects F5 and db-04 §5; I recommend tokens.json 0600 + Phase2 DPAPI (arch-05 §5.1) with a profile-scoped keyring namespace as the interim for lobby imports |
| T3 | media/vision/music/book "server import" needs the endpoint inventory task (arch-08 §8.1 S1.5) before channel A code is written |
| T4 | vision thumbs are POSTed from client WIC previews (/api/vision/photo/{id}/thumb-source, api_client.rs) - the F5 copy keeps them without re-upload; confirm we never re-upload on import |

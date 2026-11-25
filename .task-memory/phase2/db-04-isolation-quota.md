# db-04 Multi-Profile Isolation and Quota

> Author: 储海量 (data-model engineer), team fusion-refactor. Phase 2 deliverable 4/4.
> Companions: db-01-model.md (layout/pool), db-02-schema-ddl.md (tables), db-03 (import).
> Target profiles: dad / kid / mom (+ grandpa optional, pm-03 §1). ASCII per lead gateway rule.

## 1. Physical isolation: per-profile .db files (compare + ruling)

Already settled in db-01 D1 / arch-02 §2.6 / ADR-008. The comparison the brief asks for:

| dimension | single DB + profile_id row isolation | per-profile files (CHOSEN) |
|---|---|---|
| concurrency | one WAL writer for all profiles; dad's 4K playback heartbeat contends with kid's scan | independent WAL per profile; three parallel instances never contend |
| backup / restore | must filter rows by profile_id, easy to leak cross-profile | copy/zip a whole profile dir; restore is a file copy |
| size | one file grows unbounded, VACUUM affects everyone | per-profile files; kid's tiny DB never inherits dad's rows |
| migration complexity | every migration must be profile-aware, rollback is row-level | migration is per-file; rollback = restore that profile's snapshot |
| F5 import | importer must rewrite profile_id columns | importer copies the old file, keeps ids and user_version |
| risk | a bug in one WHERE clause leaks data across users (family scenario: unacceptable) | physical boundary - bugs cannot cross it |

Ruling: per-profile files, matching arch-02 §2.6's directory tree and ADR-008
("卸载保留 %LOCALAPPDATA%，彻底清除走设置页显式动作"). Row-level `profile_id` is still used INSIDE
shared-shape tables (meta.kv_store keys, thumbnails.domain) so queries stay unambiguous.

## 2. Isolation boundary (what belongs to a profile)

| data | location | owner | note |
|---|---|---|---|
| config.toml, tokens.json, panic.log, app.log | profiles/<name>/ | per profile | tokens.json 0600, never in any DB |
| meta.db + 5 domain DBs (+ -wal/-shm) | profiles/<name>/db/ | per profile | 6 files, db-01 §3.1 |
| thumbnails / downloads / preview cache | profiles/<name>/cache/ | per profile | dad's 4K stills never evict kid's grid thumbs |
| play_progress / reading_progress / favorites / playlists | profiles/<name>/db/meta.db, domain DBs | per profile | IMPORTANT: these are per-profile rows, not per-login-user; if dad and kid use the same server account they still see separate local progress (server remains the merge point) |
| port / instance lock | OS TCP port | per profile | §3 |

## 3. Port allocation and profile registry

- Ruled formula (ADR-001/arch-02 §2.6): `port = 47830 + hash(profile_name) % 1000`.
  Coexistence catch: legacy clients occupy 47830 (vision) / 47831 (media) - the new base must
  avoid that段【待确认: lead proposes 47850】; record the final base in core::constants.
- Registry (NEW, root level, NOT inside a profile):
  `%LOCALAPPDATA%\hermitix-htpc\profiles\registry.db`, table
  `profile_registry(name TEXT PK, port INTEGER, created_at TEXT, last_launched_at TEXT,
  last_active_domain TEXT, schema_hint INTEGER)`.
  Written at profile creation / first launch; used by the launcher UI and by diagnostics.
- Conflict handling at startup: try bind 127.0.0.1:port. If bound -> probe the owner
  (lobby's PID-liveness idea, arch-01 §1.2-6) -> if the owner is a stale process of the SAME
  profile, reclaim and continue; if it is another instance of the same profile, send the
  "show" wake command and exit(0); if it is an unrelated process, re-hash with a salt
  (47850 + hash(name,salt) % 1000), persist the new port in profile_registry, and log it.
- dad/kid/mom three-instance parallelism is then a hard acceptance item (arch-06 多 Profile row):
  launch all three, each changes settings/cache/token, then cross-assert
  (db-04 §6 verification).

## 4. kid control (COM-12) - storage and enforcement points

- PIN: docs 架构设计.md §9 rules argon2id. CONSTRAINT: arch-05 §5.3 "新增依赖：无" (workspace
  deps are frozen), so P0 does NOT add a KDF crate. RECOMMENDATION
  【待确认 for PM/backend】: the PIN lives on the SERVER (auth-plugin already stores argon2id),
  the client calls it on "extend 30 min" and caches only
  `kid_unlock_until` (timestamp) in meta.kv_store; a purely local PIN hash is Phase 2 and needs
  an ADR for the new dependency (or DPAPI-protected local file, db-01 §7).
- Time limit / bedtime window: local policy rows in meta.kv_store keys
  `parental.<domain>.daily_limit_secs`, `parental.bedtime.start/end`, `parental.grace_pin`;
  enforced by the UiShell foreground timer (pm-04 §2 COM-12 hook) + each domain's query-layer
  filter hook, NOT by a separate DB. Server keeps the authoritative policy for cross-device;
  the client applies its local copy offline and re-syncs on login.
- Content rating filter: applied in the domain `items` read path (a filter function in each
  domain crate). No schema change: rating columns already exist (media/vision/lobby rows).
- Enforcement audit: write `parental_events(id, profile, domain, event, at, detail)` in
  meta.db so "拦截 100% 生效 / 误拦截=0" (pm-03 §4) is verifiable after the fact.

## 5. Disk quota and cleanup (per profile)

| cache | default cap | basis | eviction |
|---|---|---|---|
| thumbnails (all domains) | 512 MB | ASSUMPTION - vision today has no cap constant (cache.rs:20 enforce_cap takes a caller-supplied max_bytes); tune after the W1 baseline | LRU by access_at (db-02 §2.2), sweep at startup + idle orchestrator tick |
| vision recordings/preview | 2 GB | vision-specific, largest objects | LRU + explicit "keep" flag column in vision.photos |
| downloads (net::download partials, MED-22/BOO-25) | 20 GB | largest by far; disk-bound | LRU + user-visible download manager (never silently delete a paused task) |
| lobby emulator/steam cache | 1 GB | hermit-steam metadata + package artifacts | LRU on metadata_cache.expires_at + artifact cleanup on install |
| logs | 10 MB (5MB x2 generations) | media's existing rotate pattern (library.rs:8-16) | rotation, not LRU |

Quota accounting is a single SQL sweep per domain (db-02 §4.1 idx_thumb_lru), so the eviction
cost is O(rows scanned) not O(files stat). A "clear cache" entry in hermitix-settings wipes
cache/ and truncates the index rows in one transaction (never touches db/).
Entitlement per profile: kid gets the same caps (predictability) but a settings toggle to
halve them; grandpa profile uses the same tree (T19 in pm-04 - optional profile).

## 6. Verification: three parallel instances, zero cross-talk

1. Launch dad/kid/mom simultaneously (three ports, three profile dirs).
2. In each: log in with a DIFFERENT server account, change theme/lang, import different media,
   write playback progress and a favorite.
3. Cross-assert: (a) file-level - snapshot each profile dir, assert no shared file handles
   except the read-only shared GTK runtime; (b) row-level - each profile's
   playback_progress/favorites/kv_store contain ONLY its own rows; (c) token-level -
   dad's tokens.json is not readable/used by kid's instance (kid's token request set differs);
   (d) keyring - legacy lobby tokens must NOT collide: the OS keyring is per-Windows-user, so
   keying by service "hermitix-lobby" (hermit-platform lib.rs:85-94) WOULD share one token across
   dad/kid/mom. Fix: namespace the service as "hermitix-htpc/<profile>" during F5 import and
   thereafter (or move to tokens.json 0600 + DPAPI per arch-05 §5.1).
4. Instance-lock: assert three ports stay distinct and no instance reports "already running".

## 7. Profile switch overhead

- DB: nothing to rebuild. r2d2 pools and ATTACHes persist for the process lifetime (db-01 §0.1);
  switching profiles is a process relaunch (each profile = its own process + its own port), so
  in-process "profile switch" does not exist by design.
- In-memory caches: ConfigStore watch channel reset, theme CSS re-injected, UiMsg channels of
  the previous domain drained/aborted.
- Guard release order on domain shutdown (unchanged from arch, listed for completeness):
  abort_all() -> drop domain state (releases Viewer.raw_bytes etc.) -> Guards RAII Drop
  (GPU/Audio/Io) -> only then the new domain's force_acquire may run. Never acquire before the
  previous release; the 500ms budget (arch-06) already covers this path.

## 8. Retention and deletion policy (per profile)

- Recycle bin: vision.deleted_at + purge_after = +30 days (db-02 §3.3), swept at idle tick,
  notification on final delete (pm-03 story).
- Tokens: revoke on logout (DELETE /api/auth/logout then delete tokens.json).
- Uninstall: ADR-008 keeps profiles/; explicit "delete profile data" in settings writes a
  tombstone and unlinks the 6 DBs + cache dir + tokens.json in that order (tokens first).

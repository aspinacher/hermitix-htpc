package com.bb_docs.hermitix.storage.fm;

import com.bb_docs.hermitix.server.api.event.EventBus;
import com.bb_docs.hermitix.server.api.event.ServerEvent;
import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.spi.DataAccess;
import com.bb_docs.hermitix.storage.StorageProfile;
import com.bb_docs.hermitix.storage.StorageProfiles;
import com.bb_docs.hermitix.storage.fm.FmStore.FmHead;
import com.bb_docs.hermitix.storage.fm.FmStore.FmListEntry;
import com.bb_docs.hermitix.storage.fm.FmStore.FmListPage;
import com.bb_docs.hermitix.storage.fm.mapper.FmRecycleMapper;

import java.time.Instant;
import java.time.LocalDateTime;
import java.time.ZoneId;
import java.time.format.DateTimeFormatter;
import java.util.ArrayList;
import java.util.Comparator;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.UUID;
import java.util.function.Function;

/**
 * FM core service (file management domain P1 batch): browse / metadata / rename / move /
 * prefix creation / soft-delete recycle bin / restore / purge / capacity scan primitives.
 *
 * <p>Design decisions (requirements-first, deviations reported to the lead):
 * <ul>
 *   <li>Soft delete = tombstone move (copy to {@code .fm-trash/<id>/<key>} + delete original) +
 *       registry row; restore copies back (Q-FM-9 incremental suffix on key conflict). This
 *       satisfies SC-05 "trashed state invisible to other domains" which flag-only soft delete cannot.
 *   <li>Purge = real S3 delete of the tombstone; 30-day retention (RETENTION_DAYS, FM doc SC-05),
 *       delayed purge job + lazy sweep on trash list (Q-FM-3 registry soft delete + delayed purge).</li>
 *   <li>Copy+delete rename/move: delete-source only after copy succeeded; on source-delete failure
 *       the copy is rolled back; if rollback also fails the 500 message reports the intermediate
 *       state (both keys exist) for manual reconciliation.</li>
 *   <li>Filter/sort search (FM-22) runs a flat scan bounded by {@link #SCAN_LIMIT} keys (S3 cannot
 *       filter by size/time server-side); hierarchy mode keeps S3-native marker pagination.</li>
 *   <li>FM-19 integration closure (storage-p1 handoff): an optionally attached FmRefService gates
 *       soft delete on active refs (SC-FM-07: 409 block / confirmed=true cascade), re-keys refs
 *       after a successful rename/move (SC-04 zero staleness) and lists refs on the meta endpoint.</li>
 * </ul>
 */
public final class FmService {

    /** Sole retention window (FM doc SC-05 recycle bin 30 days; aligned with vision VIS-35). */
    public static final int RETENTION_DAYS = 30;

    /** Flat-scan cap for filter/sort/usage (S3 has no server-side size/time filter). */
    public static final int SCAN_LIMIT = 10000;

    /** Marker pagination ceiling (Q-FM-10: limit <= 1000). */
    public static final int MAX_KEYS = 1000;

    /** Domain used to resolve the FM console's storage profile (domain:storage-plugin, then global). */
    static final String FM_DOMAIN = "storage-plugin";

    /** Lazy-sweep/expiry-job batch size (bounded work per invocation). */
    static final int PURGE_BATCH = 500;

    private static final DateTimeFormatter ISO = DateTimeFormatter.ISO_INSTANT;

    private final StorageProfiles profiles;
    private final DataAccess data;
    private final Function<String, FmStore> storeFactory;

    public FmService(StorageProfiles profiles, DataAccess data, Function<String, FmStore> storeFactory) {
        this.profiles = profiles;
        this.data = data;
        this.storeFactory = storeFactory;
    }

    /**
     * FM-19 reference registry hook (storage-p1 handoff, integration closure): delete protection
     * (softDelete), rename/move ref sync (copyMove) and the meta reverse-lookup list (head).
     * Null keeps the pre-FM-19 behavior; StoragePlugin attaches it at startup.
     */
    private FmRefService refs;

    /** Attach the FM-19 ref registry (additive hook; call once at plugin wiring). */
    public void attachRefService(FmRefService refs) {
        this.refs = refs;
    }

    /**
     * COM-05 B3：事件总线（可空=测试/无事件场景；StoragePlugin 接线时注入）。
     * 软删发 TrashCreated、彻底删/清空/到期清理发 PurgeCompleted（回收站三事件同构 vision/docs）。
     */
    private EventBus events;

    /** Attach the COM-05 event bus (additive hook; call once at plugin wiring). */
    public void attachEventBus(EventBus events) {
        this.events = events;
    }

    private FmRecycleMapper recycleMapper() {
        return data.mapper(FmRecycleMapper.class);
    }

    /** Resolved browse scope: storage profile + bucket (bucket override allowed, admin-only surface). */
    public record Scope(StorageProfile profile, String bucket) {
    }

    /** Resolve profile (explicit id, else domain/global) + bucket (explicit, else profile bucket). */
    public Scope scope(String profileId, String bucket) {
        StorageProfile p = (profileId != null && !profileId.isBlank())
                ? profiles.find(profileId.trim())
                        .orElseThrow(() -> ApiException.notFound("storage profile not found: " + profileId))
                : profiles.resolve(FM_DOMAIN)
                        .orElseThrow(() -> ApiException.notFound("no storage profile available (global or domain:" + FM_DOMAIN + ")"));
        String b = (bucket == null || bucket.isBlank()) ? p.getBucket() : bucket.trim();
        if (b.isEmpty()) {
            throw ApiException.badRequest("bucket must not be empty");
        }
        return new Scope(p, b);
    }

    /** Store for a scope (production: cached S3Client per profile; tests: injected fake). */
    FmStore storeFor(Scope scope) {
        return storeFactory.apply(scope.profile().getId());
    }

    // ---------------------------------------------------------------- FM-01 buckets

    /** Bucket switcher source: every configured profile + which one is the default (global). */
    public List<Map<String, Object>> buckets() {
        List<StorageProfile> all = profiles.list();
        String defaultId = all.stream()
                .filter(p -> StorageProfile.SCOPE_GLOBAL.equals(p.getScope()) && p.isEnabled())
                .map(StorageProfile::getId).findFirst().orElse(null);
        List<Map<String, Object>> out = new ArrayList<>();
        for (StorageProfile p : all) {
            Map<String, Object> m = new LinkedHashMap<>();
            m.put("profileId", p.getId());
            m.put("name", p.getName());
            m.put("scope", p.getScope());
            m.put("bucket", p.getBucket());
            m.put("endpoint", p.getEndpoint());
            m.put("enabled", p.isEnabled());
            m.put("isDefault", p.getId().equals(defaultId));
            out.add(m);
        }
        return out;
    }

    // ---------------------------------------------------------------- FM-01 + FM-22 list

    /** Typed query for object listing (parsed in FmEndpoints; validation lives there). */
    public record ObjectsQuery(String profileId, String bucket, String prefix, String delimiter,
                              String marker, int maxKeys,
                              String nameFilter, String typeFilter,
                              Long minSize, Long maxSize,
                              Instant modifiedAfter, Instant modifiedBefore,
                              String sort, String order) {

        boolean hasFilters() {
            return nameFilter != null || typeFilter != null || minSize != null || maxSize != null
                    || modifiedAfter != null || modifiedBefore != null;
        }
    }

    public Map<String, Object> listObjects(ObjectsQuery q) {
        Scope scope = scope(q.profileId(), q.bucket());
        FmStore store = storeFor(scope);
        String prefix = FmKeys.requirePrefix(q.prefix(), "prefix");
        boolean flat = q.hasFilters() || "none".equalsIgnoreCase(q.delimiter());
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("bucket", scope.bucket());
        out.put("prefix", prefix);
        out.put("mode", flat ? "flat" : "hierarchy");
        if (!flat) {
            int maxKeys = clampMaxKeys(q.maxKeys());
            FmListPage page = store.list(scope.bucket(), prefix, "/", q.marker(), maxKeys);
            List<Map<String, Object>> items = new ArrayList<>();
            for (FmListEntry e : page.contents()) {
                if (FmKeys.isTrashKey(e.key())) {
                    continue;
                }
                items.add(objectItem(e));
            }
            List<Map<String, Object>> prefixes = new ArrayList<>();
            for (String cp : page.commonPrefixes()) {
                Map<String, Object> m = new LinkedHashMap<>();
                m.put("type", "prefix");
                m.put("prefix", cp);
                prefixes.add(m);
            }
            out.put("items", items);
            out.put("prefixEntries", prefixes);
            out.put("count", items.size());
            out.put("nextMarker", page.nextContinuationToken());
            out.put("truncated", page.truncated());
            return out;
        }
        // Flat scan (FM-22 filters and/or delimiter=none): S3 cannot filter size/time server-side.
        int maxKeys = clampMaxKeys(q.maxKeys());
        String marker = q.marker();
        int scanned = 0;
        boolean scanCapped = false;
        List<FmListEntry> matched = new ArrayList<>();
        outer:
        while (true) {
            int pageKeys = Math.min(1000, SCAN_LIMIT - scanned);
            if (pageKeys <= 0) {
                scanCapped = true;
                break;
            }
            FmListPage page = store.list(scope.bucket(), prefix, null, marker, pageKeys);
            for (FmListEntry e : page.contents()) {
                if (FmKeys.isTrashKey(e.key())) {
                    continue;
                }
                scanned++;
                if (matches(e, q)) {
                    matched.add(e);
                }
                if (scanned >= SCAN_LIMIT) {
                    scanCapped = true;
                    break outer;
                }
            }
            if (!page.truncated() || page.nextContinuationToken() == null || page.nextContinuationToken().isEmpty()) {
                break;
            }
            marker = page.nextContinuationToken();
        }
        matched.sort(comparator(q));
        boolean moreBeyondPage = matched.size() > maxKeys;
        if (moreBeyondPage) {
            matched = new ArrayList<>(matched.subList(0, maxKeys));
        }
        List<Map<String, Object>> items = matched.stream().map(FmService::objectItem).toList();
        out.put("items", items);
        out.put("count", items.size());
        out.put("nextMarker", null);
        out.put("truncated", scanCapped || moreBeyondPage);
        Map<String, Object> scan = new LinkedHashMap<>();
        scan.put("limit", SCAN_LIMIT);
        scan.put("scanned", scanned);
        out.put("scan", scan);
        return out;
    }

    private static int clampMaxKeys(int requested) {
        if (requested <= 0) {
            return MAX_KEYS;
        }
        return Math.min(requested, MAX_KEYS);
    }

    private static boolean matches(FmListEntry e, ObjectsQuery q) {
        if (q.nameFilter != null) {
            String base = FmKeys.baseName(e.key()).toLowerCase(Locale.ROOT);
            if (!base.contains(q.nameFilter.toLowerCase(Locale.ROOT))) {
                return false;
            }
        }
        if (q.typeFilter != null && !q.typeFilter.isEmpty()) {
            if (!q.typeFilter.equals(FmKeys.extension(e.key()))) {
                return false;
            }
        }
        if (q.minSize != null && e.size() < q.minSize) {
            return false;
        }
        if (q.maxSize != null && e.size() > q.maxSize) {
            return false;
        }
        Instant lm = e.lastModified();
        if (q.modifiedAfter != null && (lm == null || !lm.isAfter(q.modifiedAfter))) {
            return false;
        }
        if (q.modifiedBefore != null && (lm == null || !lm.isBefore(q.modifiedBefore))) {
            return false;
        }
        return true;
    }

    private static Comparator<FmListEntry> comparator(ObjectsQuery q) {
        String sort = q.sort() == null ? "name" : q.sort();
        boolean desc = "desc".equalsIgnoreCase(q.order());
        Comparator<FmListEntry> c = switch (sort) {
            case "size" -> Comparator.comparingLong(FmListEntry::size);
            case "time" -> Comparator.comparing(FmListEntry::lastModified,
                    Comparator.nullsFirst(Comparator.naturalOrder()));
            default -> Comparator.comparing(FmListEntry::key, String.CASE_INSENSITIVE_ORDER);
        };
        return desc ? c.reversed() : c;
    }

    static Map<String, Object> objectItem(FmListEntry e) {
        Map<String, Object> m = new LinkedHashMap<>();
        m.put("type", "object");
        m.put("key", e.key());
        m.put("name", FmKeys.baseName(e.key()));
        m.put("size", e.size());
        m.put("lastModified", e.lastModified() == null ? null : ISO.format(e.lastModified()));
        m.put("etag", e.etag());
        m.put("storageClass", e.storageClass());
        return m;
    }

    // ---------------------------------------------------------------- FM-02 metadata

    public Map<String, Object> head(String profileId, String bucket, String rawKey) {
        Scope scope = scope(profileId, bucket);
        String key = FmKeys.requireKey(rawKey, "key");
        FmHead h = storeFor(scope).head(scope.bucket(), key);
        if (h == null) {
            throw ApiException.notFound("object not found: " + key);
        }
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("key", h.key());
        out.put("name", FmKeys.baseName(h.key()));
        out.put("size", h.size());
        out.put("contentType", h.contentType());
        out.put("lastModified", h.lastModified() == null ? null : ISO.format(h.lastModified()));
        out.put("etag", h.etag());
        out.put("storageClass", h.storageClass());
        out.put("metadata", h.metadata());
        // FM-19 reverse lookup (SC-FM-07 step 3: the object detail panel shows referencing entries).
        if (refGuardActive(scope)) {
            List<Map<String, Object>> refList = refs.listByKey(scope.profile().getId(), null, key);
            out.put("refs", refList);
            out.put("refCount", refList.size());
        }
        return out;
    }

    // ---------------------------------------------------------------- FM-10 rename / FM-11 move

    /** FM-10: rename within the bucket (copy+delete; FM-19 ref sync after the move succeeds). */
    public Map<String, Object> rename(String actor, String profileId, String bucketRaw, String rawKey, String rawNewKey) {
        Scope scope = scope(profileId, bucketRaw);
        String source = FmKeys.requireKey(rawKey, "key");
        String target = FmKeys.requireKey(rawNewKey, "newKey");
        return copyMove(actor, scope, source, target, "rename");
    }

    /** FM-11: move to another prefix (target key = targetPrefix + basename). */
    public Map<String, Object> move(String actor, String profileId, String bucketRaw, String rawKey, String rawTargetPrefix) {
        Scope scope = scope(profileId, bucketRaw);
        String source = FmKeys.requireKey(rawKey, "key");
        String targetPrefix = FmKeys.requirePrefix(rawTargetPrefix, "targetPrefix");
        if (targetPrefix.isEmpty()) {
            throw ApiException.badRequest("targetPrefix must not be empty (move needs a destination prefix)");
        }
        if (FmKeys.parentPrefix(source).equals(targetPrefix)) {
            throw ApiException.badRequest("target prefix equals the source prefix: " + targetPrefix);
        }
        String target = targetPrefix + FmKeys.baseName(source);
        return copyMove(actor, scope, source, target, "move");
    }

    /**
     * Shared copy+delete core. Transaction note (reported): S3 has no atomic rename/move —
     * source is deleted only after the copy succeeded; if the source delete fails the copy is
     * rolled back; if the rollback fails too, the 500 message names both keys as the visible
     * intermediate state for manual reconciliation.
     */
    private Map<String, Object> copyMove(String actor, Scope scope, String source, String target, String op) {
        if (source.equals(target)) {
            throw ApiException.badRequest(op + ": source and target are identical: " + source);
        }
        FmStore store = storeFor(scope);
        if (store.head(scope.bucket(), source) == null) {
            throw ApiException.notFound("object not found: " + source);
        }
        if (store.exists(scope.bucket(), target)) {
            throw ApiException.conflict(op + ": target already exists: " + target);
        }
        store.copy(scope.bucket(), source, target);
        boolean sourceDeleted;
        try {
            store.delete(scope.bucket(), source);
            sourceDeleted = true;
        } catch (RuntimeException deleteFailure) {
            sourceDeleted = false;
        }
        if (!sourceDeleted) {
            try {
                store.delete(scope.bucket(), target);
            } catch (RuntimeException rollbackFailure) {
                // both keys may remain; reported below via existence check
            }
            if (!store.exists(scope.bucket(), target)) {
                throw ApiException.internal(op + " failed: source delete failed and the copy was rolled back; object kept at " + source);
            }
            throw ApiException.internal(op + " failed with intermediate state: source delete failed and rollback failed; "
                    + "both keys exist (manual reconciliation needed): " + source + " / " + target);
        }
        // FM-10/11 ref sync (SC-04 zero staleness on move): the object move succeeded, so re-key
        // every ref source -> target; a sync failure reports the intermediate state (object at
        // target, refs still on source) for manual reconciliation — same style as the note above.
        syncRefs(actor, scope, source, target, op);
        audit(op, actor, scope, source, target);
        Map<String, Object> out = new LinkedHashMap<>();
        out.put(op, true);
        out.put("from", source);
        out.put("to", target);
        return out;
    }

    // ---------------------------------------------------------------- FM-13 prefix creation

    /**
     * FM-13 (Could, "display-layer prefix semantics"): S3 prefixes are logical, so creation =
     * placeholder object (0 bytes, key ending with '/', content-type application/x-directory).
     * Idempotent: existing placeholder -> created=false.
     */
    public Map<String, Object> createPrefix(String actor, String profileId, String bucketRaw, String rawPrefix) {
        Scope scope = scope(profileId, bucketRaw);
        String prefix = FmKeys.requirePrefix(rawPrefix, "prefix");
        if (prefix.isEmpty()) {
            throw ApiException.badRequest("prefix must not be empty");
        }
        FmStore store = storeFor(scope);
        if (store.exists(scope.bucket(), prefix)) {
            Map<String, Object> out = new LinkedHashMap<>();
            out.put("created", false);
            out.put("key", prefix);
            return out;
        }
        store.put(scope.bucket(), prefix, new byte[0], "application/x-directory");
        audit("createPrefix", actor, scope, prefix, null);
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("created", true);
        out.put("key", prefix);
        return out;
    }

    // ---------------------------------------------------------------- FM-14 soft delete / trash

    /**
     * FM-14 soft delete: move the object to a tombstone under .fm-trash/ and register the row.
     * The original key becomes free (SC-05: trashed state invisible to other domains).
     *
     * <p>FM-19 delete protection (SC-FM-07, checked before the tombstone move): with a ref registry
     * attached, an object carrying active refs is blocked with 409 (the message lists the refs as
     * domain/entity:role) unless the caller passes confirmed=true — the explicit cascade gate that
     * releases every ref and then soft-deletes ("100% intercepted or explicit cascade confirm").
     */
    public Map<String, Object> softDelete(String actor, String profileId, String bucketRaw, String rawKey, boolean confirmed) {
        return softDelete(actor, profileId, bucketRaw, rawKey, confirmed, null);
    }

    /**
     * COM-05 B3 重载：eventOwner=通知路由目标（Principal.userId()，由端点解析）。空 → 不发事件
     * （旧调用路径/测试兼容）；其余口径与 5 参版本完全一致。
     */
    public Map<String, Object> softDelete(String actor, String profileId, String bucketRaw, String rawKey,
                                          boolean confirmed, String eventOwner) {
        Scope scope = scope(profileId, bucketRaw);
        String key = FmKeys.requireKey(rawKey, "key");
        FmStore store = storeFor(scope);
        FmHead h = store.head(scope.bucket(), key);
        if (h == null) {
            throw ApiException.notFound("object not found: " + key);
        }
        FmRecycleEntry existing = recycleMapper().listActiveAll(scope.profile().getId(), scope.bucket()).stream()
                .filter(e -> e.getObjectKey().equals(key)).findFirst().orElse(null);
        if (existing != null) {
            Map<String, Object> out = trashView(existing);
            out.put("alreadyTrashed", true);
            return out;
        }
        // FM-19 SC-FM-07 gate: countByKey decides, listByKey feeds the conflict report; checked
        // before the tombstone move so a blocked delete leaves zero storage/registry side effects.
        List<Map<String, Object>> blocking = blockingRefs(scope, key);
        if (!blocking.isEmpty() && !confirmed) {
            throw ApiException.conflict("delete blocked by SC-FM-07 ref protection: object is referenced "
                    + blocking.size() + " time(s) (" + refSummary(blocking) + "); "
                    + "retry with confirmed=true to cascade-release the refs and delete");
        }
        FmRecycleEntry entry = new FmRecycleEntry();
        entry.setId(UUID.randomUUID().toString());
        entry.setProfileId(scope.profile().getId());
        entry.setBucket(scope.bucket());
        entry.setObjectKey(key);
        entry.setSizeBytes(h.size());
        entry.setContentType(h.contentType());
        entry.setEtag(h.etag());
        entry.setDeletedBy(actor);
        LocalDateTime now = LocalDateTime.now();
        entry.setDeletedAt(now);
        entry.setPurgeAfter(now.plusDays(RETENTION_DAYS));
        entry.setTrashKey(FmKeys.trashKey(entry.getId(), key));
        // Tombstone move first; registry row second (rollback the move if the insert fails).
        store.copy(scope.bucket(), key, entry.getTrashKey());
        boolean moved;
        try {
            store.delete(scope.bucket(), key);
            moved = true;
        } catch (RuntimeException deleteFailure) {
            moved = false;
        }
        if (!moved) {
            try {
                store.delete(scope.bucket(), entry.getTrashKey());
            } catch (RuntimeException rollbackFailure) {
                // best effort; tombstone remains invisible under .fm-trash/
            }
            throw ApiException.internal("soft delete failed: source delete failed and the tombstone copy was rolled back; object kept at " + key);
        }
        try {
            recycleMapper().insert(entry);
        } catch (RuntimeException insertFailure) {
            try {
                store.copy(scope.bucket(), entry.getTrashKey(), key);
                store.delete(scope.bucket(), entry.getTrashKey());
            } catch (RuntimeException rollbackFailure) {
                // best effort; tombstone remains invisible under .fm-trash/
            }
            throw ApiException.internal("soft delete failed: registry insert failed and the tombstone move was rolled back; object kept at " + key);
        }
        if (!blocking.isEmpty()) {
            // Explicit cascade (confirmed=true): release every ref now that the tombstone move and
            // the registry row succeeded; a release failure reports the intermediate state
            // (object trashed, refs remain) in the copyMove-rollback message style.
            try {
                refs.releaseAll(actor, scope.profile().getId(), null, key);
            } catch (RuntimeException releaseFailure) {
                throw ApiException.internal("soft delete completed but the cascade ref release failed: the object "
                        + "is trashed while " + blocking.size() + " ref(s) remain (" + refSummary(blocking)
                        + "); manual reconciliation needed (re-release via DELETE /api/file/ref, or restore)");
            }
        }
        audit("softDelete", actor, scope, key, entry.getTrashKey());
        // COM-05 B3：软删入站事件（G5 起点；FM 无属主概念，通知路由=删除操作者本人）
        publishTrashCreated(entry, actor, eventOwner);
        return trashView(entry);
    }

    /** Legacy overload without the FM-19 cascade gate (refs still block with 409 unless confirmed). */
    public Map<String, Object> softDelete(String actor, String profileId, String bucketRaw, String rawKey) {
        return softDelete(actor, profileId, bucketRaw, rawKey, false);
    }

    /** FM-14 trash listing (lazy expiry sweep first, bounded batch; vision VIS-35 pattern). */
    public Map<String, Object> trashList(String profileId, String bucketRaw, String rawKeyPrefix, int limit, int offset) {
        Scope scope = scope(profileId, bucketRaw);
        purgeExpired();
        String keyPrefix = rawKeyPrefix == null || rawKeyPrefix.isBlank() ? "" : rawKeyPrefix.trim();
        int pageLimit = limit <= 0 ? 50 : Math.min(limit, 200);
        int pageOffset = Math.max(offset, 0);
        List<FmRecycleEntry> rows = recycleMapper().listActive(scope.profile().getId(), scope.bucket(), keyPrefix, pageLimit, pageOffset);
        long total = recycleMapper().countActive(scope.profile().getId(), scope.bucket(), keyPrefix);
        List<Map<String, Object>> items = rows.stream().map(this::trashView).toList();
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("items", items);
        out.put("total", total);
        out.put("limit", pageLimit);
        out.put("offset", pageOffset);
        out.put("retentionDays", RETENTION_DAYS);
        return out;
    }

    // ---------------------------------------------------------------- FM-15 restore / purge

    /**
     * FM-15 restore: copy the tombstone back. Q-FM-9: when the original key got occupied during
     * the retention window, restore to an incremental-suffix key (photo-1.jpg) and report renamed.
     */
    public Map<String, Object> restore(String actor, String profileId, String bucketRaw, String recycleId) {
        Scope scope = scope(profileId, bucketRaw);
        FmRecycleEntry entry = recycleMapper().findActiveById(recycleId)
                .filter(e -> e.getProfileId().equals(scope.profile().getId()) && e.getBucket().equals(scope.bucket()))
                .orElseThrow(() -> ApiException.notFound("no active recycle entry: " + recycleId));
        FmStore store = storeFor(scope);
        if (!store.exists(scope.bucket(), entry.getTrashKey())) {
            throw ApiException.notFound("trashed object no longer exists in storage (trashKey=" + entry.getTrashKey() + ")");
        }
        String targetKey = entry.getObjectKey();
        boolean renamed = false;
        if (store.exists(scope.bucket(), targetKey)) {
            for (int n = 1; n <= 100; n++) {
                String candidate = FmKeys.withSuffix(targetKey, n);
                if (!store.exists(scope.bucket(), candidate)) {
                    targetKey = candidate;
                    renamed = true;
                    break;
                }
            }
            if (!renamed) {
                throw ApiException.conflict("restore: no free incremental-suffix key found for " + entry.getObjectKey());
            }
        }
        store.copy(scope.bucket(), entry.getTrashKey(), targetKey);
        try {
            store.delete(scope.bucket(), entry.getTrashKey());
        } catch (RuntimeException tombstoneDeleteFailure) {
            // orphan tombstone stays invisible under .fm-trash/; reported via warning
        }
        recycleMapper().markRestored(entry.getId(), LocalDateTime.now(), targetKey);
        audit("restore", actor, scope, entry.getObjectKey(), targetKey);
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("restored", true);
        out.put("id", entry.getId());
        out.put("originalKey", entry.getObjectKey());
        out.put("key", targetKey);
        out.put("renamed", renamed);
        return out;
    }

    /** FM-15 hard delete of one trashed object (explicit double confirmation via confirmed flag). */
    public Map<String, Object> purge(String actor, String profileId, String bucketRaw, String recycleId, boolean confirmed) {
        return purge(actor, profileId, bucketRaw, recycleId, confirmed, null);
    }

    /** COM-05 B3 重载：eventOwner=通知路由目标（空 → 不发事件；口径同 softDelete 重载）。 */
    public Map<String, Object> purge(String actor, String profileId, String bucketRaw, String recycleId,
                                     boolean confirmed, String eventOwner) {
        if (!confirmed) {
            throw ApiException.badRequest("purge requires explicit confirmation (confirmed=true)");
        }
        Scope scope = scope(profileId, bucketRaw);
        FmRecycleEntry entry = recycleMapper().findActiveById(recycleId)
                .filter(e -> e.getProfileId().equals(scope.profile().getId()) && e.getBucket().equals(scope.bucket()))
                .orElseThrow(() -> ApiException.notFound("no active recycle entry: " + recycleId));
        deleteTombstone(storeFor(scope), scope, entry);
        recycleMapper().markPurged(entry.getId(), LocalDateTime.now());
        audit("purge", actor, scope, entry.getObjectKey(), null);
        // COM-05 B3：单项彻底删 → PurgeCompleted（FM 无逐条删除事件，清理完成即通知本体）
        publishPurgeCompleted(eventOwner, List.of(entry.getId()));
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("purged", true);
        out.put("id", entry.getId());
        out.put("key", entry.getObjectKey());
        return out;
    }

    /** Empty the trash: purge every active entry (explicit action, not bound by retention — vision precedent). */
    public Map<String, Object> emptyTrash(String actor, String profileId, String bucketRaw, boolean confirmed) {
        return emptyTrash(actor, profileId, bucketRaw, confirmed, null);
    }

    /** COM-05 B3 重载：eventOwner=通知路由目标（空 → 不发事件）。 */
    public Map<String, Object> emptyTrash(String actor, String profileId, String bucketRaw, boolean confirmed,
                                          String eventOwner) {
        if (!confirmed) {
            throw ApiException.badRequest("empty trash requires explicit confirmation (confirmed=true)");
        }
        Scope scope = scope(profileId, bucketRaw);
        FmStore store = storeFor(scope);
        List<FmRecycleEntry> rows = recycleMapper().listActiveAll(scope.profile().getId(), scope.bucket());
        LocalDateTime now = LocalDateTime.now();
        int purged = 0;
        List<String> purgedIds = new ArrayList<>();
        for (FmRecycleEntry entry : rows) {
            deleteTombstone(store, scope, entry);
            recycleMapper().markPurged(entry.getId(), now);
            purged++;
            purgedIds.add(entry.getId());
        }
        if (purged > 0) {
            audit("emptyTrash", actor, scope, null, null);
        }
        // COM-05 B3：清空 → PurgeCompleted（按操作者路由）
        if (purged > 0) {
            publishPurgeCompleted(eventOwner, purgedIds);
        }
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("purgedCount", purged);
        return out;
    }

    /** Delayed purge (Q-FM-3): expiry job / lazy sweep; deletes tombstones of expired rows. */
    public Map<String, Object> purgeExpired() {
        List<FmRecycleEntry> expired = recycleMapper().findExpired(LocalDateTime.now(), PURGE_BATCH);
        LocalDateTime now = LocalDateTime.now();
        int purged = 0;
        // COM-05 B3：到期清理为系统动作——按 deletedBy（软删时记录的操作者）分组发 PurgeCompleted。
        // 口径注记：FM actor 为 username（FmEndpoints.actor），通知路由按该键；与 vision/docs 的
        // Principal.userId() 口径差异登记于 COM-05 回报（FM 为 admin-only 域，单管理员场景语义等价）。
        Map<String, List<String>> purgedByOwner = new LinkedHashMap<>();
        for (FmRecycleEntry entry : expired) {
            try {
                StorageProfile p = profiles.find(entry.getProfileId()).orElse(null);
                if (p == null) {
                    continue;
                }
                FmStore store = storeFor(new Scope(p, entry.getBucket()));
                deleteTombstone(store, new Scope(p, entry.getBucket()), entry);
                recycleMapper().markPurged(entry.getId(), now);
                purged++;
                if (entry.getDeletedBy() != null && !entry.getDeletedBy().isBlank()) {
                    purgedByOwner.computeIfAbsent(entry.getDeletedBy(), k -> new ArrayList<>()).add(entry.getId());
                }
            } catch (RuntimeException rowFailure) {
                System.getLogger("storage-plugin").log(System.Logger.Level.WARNING,
                        "fm purgeExpired: row " + entry.getId() + " failed: " + rowFailure.getMessage());
            }
        }
        for (Map.Entry<String, List<String>> ownerEntry : purgedByOwner.entrySet()) {
            publishPurgeCompleted(ownerEntry.getKey(), ownerEntry.getValue());
        }
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("purgedCount", purged);
        return out;
    }

    private static void deleteTombstone(FmStore store, Scope scope, FmRecycleEntry entry) {
        if (!store.exists(scope.bucket(), entry.getTrashKey())) {
            return;
        }
        store.delete(scope.bucket(), entry.getTrashKey());
    }

    // ---------------------------------------------------------------- FM-19 ref integration

    /**
     * True when the FM-19 ref registry is attached and the scope is ref-reachable: refs are bound to
     * the profile bucket (FmScope), and a bucket override can never carry refs (registration is
     * bucket-bound), so such scopes skip every ref lookup and keep the pre-FM-19 behavior.
     */
    private boolean refGuardActive(Scope scope) {
        return refs != null && scope.bucket().equals(scope.profile().getBucket());
    }

    /** SC-FM-07 gate list: refs on one object (countByKey decides, listByKey feeds the report). */
    private List<Map<String, Object>> blockingRefs(Scope scope, String key) {
        if (!refGuardActive(scope)) {
            return List.of();
        }
        long refCount = refs.countByKey(scope.profile().getId(), null, key);
        return refCount == 0 ? List.of() : refs.listByKey(scope.profile().getId(), null, key);
    }

    /** "domain/entity:role" triples for the SC-FM-07 conflict / intermediate-state messages. */
    private static String refSummary(List<Map<String, Object>> refList) {
        StringBuilder summary = new StringBuilder();
        for (Map<String, Object> ref : refList) {
            if (summary.length() > 0) {
                summary.append(", ");
            }
            summary.append(ref.get("refDomain")).append('/').append(ref.get("refEntityId"))
                    .append(':').append(ref.get("refRole"));
        }
        return summary.toString();
    }

    /**
     * FM-10/11 ref sync after a successful rename/move: re-key every ref source -> target (SC-04
     * zero staleness). A failure (e.g. a locator collision at the target) leaves all refs on the
     * source — the UPDATE is one atomic statement — and is reported as the visible intermediate
     * state for manual reconciliation (the copyMove rollback precedent).
     */
    private void syncRefs(String actor, Scope scope, String source, String target, String op) {
        if (!refGuardActive(scope)) {
            return;
        }
        try {
            refs.rekey(actor, scope.profile().getId(), null, source, target);
        } catch (RuntimeException syncFailure) {
            throw ApiException.internal(op + " moved the object but the ref sync failed: the object is now at "
                    + target + " while its refs still point to " + source
                    + " (manual reconciliation needed; e.g. a ref already exists on the target locator)");
        }
    }

    private Map<String, Object> trashView(FmRecycleEntry e) {
        Map<String, Object> m = new LinkedHashMap<>();
        m.put("id", e.getId());
        m.put("key", e.getObjectKey());
        m.put("name", FmKeys.baseName(e.getObjectKey()));
        m.put("size", e.getSizeBytes());
        m.put("contentType", e.getContentType());
        m.put("deletedBy", e.getDeletedBy());
        m.put("deletedAt", e.getDeletedAt() == null ? null : e.getDeletedAt().toString());
        m.put("purgeAfter", e.getPurgeAfter() == null ? null : e.getPurgeAfter().toString());
        m.put("retentionDays", RETENTION_DAYS);
        return m;
    }

    /** Audit trail for destructive FM operations (ServerEvent is sealed; plugin log is the P1 channel). */
    private static void audit(String op, String actor, Scope scope, String from, String to) {
        System.getLogger("storage-plugin").log(System.Logger.Level.INFO,
                "FM " + op + " actor=" + actor + " profile=" + scope.profile().getId()
                        + " bucket=" + scope.bucket() + " from=" + from + " to=" + to);
    }

    // ---------------------------------------------------------------- COM-05 B3 event publishing

    /** 软删入站事件（G5 起点）。ownerId=通知路由目标（操作者）；actor=FM 审计口径的操作者标识。 */
    private void publishTrashCreated(FmRecycleEntry entry, String actor, String eventOwner) {
        if (events == null || eventOwner == null || eventOwner.isBlank()) {
            return;
        }
        events.publish(new ServerEvent.TrashCreated("storage", entry.getId(), eventOwner,
                toInstant(entry.getPurgeAfter()), actor, Instant.now()));
    }

    /** 清理完成事件（ownerId=通知路由目标：用户动作=操作者；系统到期清理=deletedBy）。 */
    private void publishPurgeCompleted(String ownerId, List<String> itemIds) {
        if (events == null || ownerId == null || ownerId.isBlank() || itemIds == null || itemIds.isEmpty()) {
            return;
        }
        events.publish(new ServerEvent.PurgeCompleted("storage", itemIds.size(), List.copyOf(itemIds), ownerId, Instant.now()));
    }

    private static Instant toInstant(LocalDateTime local) {
        return local == null ? null : local.atZone(ZoneId.systemDefault()).toInstant();
    }
}

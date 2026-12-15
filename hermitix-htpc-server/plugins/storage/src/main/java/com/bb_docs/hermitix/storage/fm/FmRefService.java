package com.bb_docs.hermitix.storage.fm;

import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.spi.DataAccess;
import com.bb_docs.hermitix.storage.StorageProfiles;
import com.bb_docs.hermitix.storage.fm.mapper.FmRefMapper;

import java.nio.charset.StandardCharsets;
import java.time.LocalDateTime;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.Set;
import java.util.UUID;

/**
 * FM-19 cross-domain reference registry (file_ref locator model; FM doc 8.2 / SC-FM-07).
 *
 * <p>Design notes (reported):
 * <ul>
 *   <li>Locator-only: a ref stores (bucket, object_key, ref_domain, ref_entity_id) and never the
 *       content; object existence is not checked here (S3 is the sole truth source; the console
 *       verifies via /api/file/object/meta).</li>
 *   <li>Idempotent registration: unique locator (uk_fm_ref_locator) + find-then-insert; a racing
 *       duplicate insert is re-read and reported as created=false.</li>
 *   <li>Whitelists frozen by the requirements: ref_domain = media/vision/music/book/learn
 *       (SC-FM-07); ref_role = source/output/derived (FM doc 8.2).</li>
 *   <li>object_key capped at 500 bytes (fm_ref column width, house convention); shape/traversal
 *       governed by FmKeys.</li>
 *   <li>Delete protection (FM-19 acceptance: referenced object deletion blocked) is enforced by
 *       FmService.softDelete (integration closure): countByKey() gates the tombstone move and
 *       releaseAll() is the explicit cascade (confirmed=true) per SC-FM-07.</li>
 *   <li>Ref sync (FM-10/11, SC-04 zero staleness on move): rekey() re-keys every ref after a
 *       successful rename/move (FmService.copyMove); a locator collision at the target fails the
 *       whole re-key atomically and the caller reports the intermediate state.</li>
 * </ul>
 */
public final class FmRefService {

    /** SC-FM-07 whitelist: the five domains allowed to register refs. */
    static final Set<String> REF_DOMAINS = Set.of("media", "vision", "music", "book", "learn");

    /** FM doc 8.2 ref roles. */
    static final Set<String> REF_ROLES = Set.of("source", "output", "derived");

    /** fm_ref.object_key column width (house convention + unique-index byte budget). */
    static final int MAX_KEY_BYTES = 500;

    /** fm_ref.ref_entity_id column width. */
    static final int MAX_ENTITY_ID_LENGTH = 64;

    private final DataAccess data;
    private final StorageProfiles profiles;

    public FmRefService(DataAccess data, StorageProfiles profiles) {
        this.data = data;
        this.profiles = profiles;
    }

    private FmRefMapper mapper() {
        return data.mapper(FmRefMapper.class);
    }

    /** Register one locator ref; idempotent on (bucket, key, domain, entity). */
    public Map<String, Object> register(String actor, String profileId, String bucketRaw, String rawKey,
                                        String refDomain, String refEntityId, String refRole) {
        String domain = requireRefDomain(refDomain);
        String role = refRole == null || refRole.isBlank() ? "source" : requireRefRole(refRole);
        String entity = requireEntityId(refEntityId);
        String key = requireRefKey(rawKey);
        FmScope.Resolved scope = FmScope.resolve(profiles, profileId, bucketRaw);
        FmRefEntry existing = mapper().findByLocator(scope.bucket(), key, domain, entity);
        if (existing != null) {
            Map<String, Object> out = view(existing);
            out.put("created", false);
            return out;
        }
        FmRefEntry row = new FmRefEntry();
        row.setId(UUID.randomUUID().toString());
        row.setProfileId(scope.profile().getId());
        row.setBucket(scope.bucket());
        row.setObjectKey(key);
        row.setRefDomain(domain);
        row.setRefEntityId(entity);
        row.setRefRole(role);
        row.setCreatedBy(actor);
        row.setCreatedAt(LocalDateTime.now());
        try {
            mapper().insert(row);
        } catch (RuntimeException race) {
            FmRefEntry raced = mapper().findByLocator(scope.bucket(), key, domain, entity);
            if (raced != null) {
                Map<String, Object> out = view(raced);
                out.put("created", false);
                return out;
            }
            throw race;
        }
        audit("registerRef", actor, scope, key, domain + ":" + entity + ":" + role);
        Map<String, Object> out = view(row);
        out.put("created", true);
        return out;
    }

    /** Reverse lookup (FM-19): every ref on one object locator. */
    public List<Map<String, Object>> listByKey(String profileId, String bucketRaw, String rawKey) {
        String key = requireRefKey(rawKey);
        FmScope.Resolved scope = FmScope.resolve(profiles, profileId, bucketRaw);
        return mapper().listByKey(scope.bucket(), key).stream().map(FmRefService::view).toList();
    }

    /** Forward lookup: every object referenced by one domain entity. */
    public List<Map<String, Object>> listByEntity(String refDomain, String refEntityId) {
        String domain = requireRefDomain(refDomain);
        String entity = requireEntityId(refEntityId);
        return mapper().listByEntity(domain, entity).stream().map(FmRefService::view).toList();
    }

    /** Release one locator ref (the owning domain deregisters); true when a row was removed. */
    public boolean release(String actor, String profileId, String bucketRaw, String rawKey,
                           String refDomain, String refEntityId) {
        String domain = requireRefDomain(refDomain);
        String entity = requireEntityId(refEntityId);
        String key = requireRefKey(rawKey);
        FmScope.Resolved scope = FmScope.resolve(profiles, profileId, bucketRaw);
        int removed = mapper().deleteByLocator(scope.bucket(), key, domain, entity);
        if (removed > 0) {
            audit("releaseRef", actor, scope, key, domain + ":" + entity);
        }
        return removed > 0;
    }

    /** Delete-protection hook (FM-19 handoff): active ref count for an object locator. */
    public long countByKey(String profileId, String bucketRaw, String rawKey) {
        String key = requireRefKey(rawKey);
        FmScope.Resolved scope = FmScope.resolve(profiles, profileId, bucketRaw);
        return mapper().countByKey(scope.bucket(), key);
    }

    /**
     * FM-19 cascade release (SC-FM-07 confirmed delete): release every ref on one locator.
     * Returns the released ref views (domain/entity/role) for the caller audit/report.
     */
    public List<Map<String, Object>> releaseAll(String actor, String profileId, String bucketRaw, String rawKey) {
        String key = requireRefKey(rawKey);
        FmScope.Resolved scope = FmScope.resolve(profiles, profileId, bucketRaw);
        List<Map<String, Object>> released = mapper().listByKey(scope.bucket(), key).stream()
                .map(FmRefService::view).toList();
        int removed = mapper().deleteByKey(scope.bucket(), key);
        if (removed > 0) {
            audit("releaseAllRefs", actor, scope, key, removed + " refs");
        }
        return released;
    }

    /**
     * FM-10/11 ref sync (SC-04 zero staleness on move): re-key every ref on oldKey to newKey
     * after a successful rename/move; returns the affected row count. A locator collision at the
     * target (same domain+entity already refing newKey) fails the whole re-key atomically — the
     * caller reports the intermediate state (the copyMove precedent).
     */
    public int rekey(String actor, String profileId, String bucketRaw, String oldKey, String newKey) {
        String oldK = requireRefKey(oldKey);
        String newK = requireRefKey(newKey);
        FmScope.Resolved scope = FmScope.resolve(profiles, profileId, bucketRaw);
        int updated = mapper().updateKey(scope.bucket(), oldK, newK);
        if (updated > 0) {
            audit("rekeyRef", actor, scope, oldK + " -> " + newK, updated + " refs");
        }
        return updated;
    }

    private static Map<String, Object> view(FmRefEntry e) {
        Map<String, Object> m = new LinkedHashMap<>();
        m.put("id", e.getId());
        m.put("profileId", e.getProfileId());
        m.put("bucket", e.getBucket());
        m.put("key", e.getObjectKey());
        m.put("refDomain", e.getRefDomain());
        m.put("refEntityId", e.getRefEntityId());
        m.put("refRole", e.getRefRole());
        m.put("createdBy", e.getCreatedBy());
        m.put("createdAt", e.getCreatedAt() == null ? null : e.getCreatedAt().toString());
        return m;
    }

    private static String requireRefDomain(String raw) {
        if (raw == null || raw.isBlank()) {
            throw ApiException.badRequest("refDomain is required (whitelist: "
                    + String.join("/", REF_DOMAINS) + ")");
        }
        String domain = raw.trim().toLowerCase(Locale.ROOT);
        if (!REF_DOMAINS.contains(domain)) {
            throw ApiException.badRequest("refDomain not in SC-FM-07 whitelist " + REF_DOMAINS + ": " + raw);
        }
        return domain;
    }

    private static String requireRefRole(String raw) {
        String role = raw.trim().toLowerCase(Locale.ROOT);
        if (!REF_ROLES.contains(role)) {
            throw ApiException.badRequest("refRole must be one of " + REF_ROLES + ": " + raw);
        }
        return role;
    }

    private static String requireEntityId(String raw) {
        if (raw == null || raw.isBlank()) {
            throw ApiException.badRequest("refEntityId is required");
        }
        String entity = raw.trim();
        if (entity.length() > MAX_ENTITY_ID_LENGTH) {
            throw ApiException.badRequest("refEntityId exceeds " + MAX_ENTITY_ID_LENGTH + " characters");
        }
        return entity;
    }

    private static String requireRefKey(String raw) {
        String key = FmKeys.requireKey(raw, "key");
        if (key.getBytes(StandardCharsets.UTF_8).length > MAX_KEY_BYTES) {
            throw ApiException.badRequest("key exceeds the fm_ref " + MAX_KEY_BYTES + "-byte limit");
        }
        return key;
    }

    private static void audit(String op, String actor, FmScope.Resolved scope, String from, String to) {
        System.getLogger("storage-plugin").log(System.Logger.Level.INFO,
                "FM " + op + " actor=" + actor + " profile=" + scope.profile().getId()
                        + " bucket=" + scope.bucket() + " from=" + from + " to=" + to);
    }
}

package com.bb_docs.hermitix.storage.fm;

import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.plugin.PluginContext;
import com.bb_docs.hermitix.server.api.storage.StorageAccess;
import com.bb_docs.hermitix.storage.StorageProfile;
import com.bb_docs.hermitix.storage.StorageProfiles;
import com.bb_docs.hermitix.storage.StorageProfilesService;

import java.time.Instant;
import java.util.LinkedHashMap;
import java.util.Map;
import java.util.UUID;
import java.util.regex.Pattern;

/**
 * FM-07 presigned transfer credentials for the file management domain (storage-domain batch).
 *
 * <p>"presign unified management" landing point: every credential issued here goes through the
 * unified storage S3 SPI (StorageProfilesService.access -> StorageAccess.presignPut/presignGet,
 * round 233) — the file domain builds no S3 client and no presigner of its own.
 *
 * <p>Design notes (reported):
 * <ul>
 *   <li>Single PUT up to 2GB (media blueprint MEDIA-21: &gt;2GB refused 400); multipart/FM-G11
 *       is a deferred pool (client-side chunking; hermitix-files crate unbuilt, Q-FM-1).</li>
 *   <li>Server-generated keys by default (prefix + UUID + sanitized file name): the client never
 *       injects an arbitrary key. An explicit key is accepted only under the requested prefix —
 *       retry/renewal re-requests the same key, so re-upload is idempotent overwrite.</li>
 *   <li>No existence check here (presign is pure local signing; the media exists-check is a
 *       network probe). Overwrite semantics are acceptable: S3 is the sole truth source and the
 *       console browse surface shows every object immediately.</li>
 *   <li>TTL is config-driven (fm.presign-ttl-seconds, default 900) and clamped to [1, 900]:
 *       FM doc section 7 NFR "presign expiry &lt;= 15min" — config may lower, never raise.</li>
 *   <li>Credentials are bound to the profile bucket (the SPI has no cross-bucket mode); an
 *       explicit bucket parameter must match (FmScope).</li>
 * </ul>
 */
public final class FmTransferService {

    /** Single-PUT ceiling (media blueprint MEDIA-21; multipart/FM-G11 deferred). */
    public static final long MAX_SINGLE_PUT_BYTES = 2L * 1024 * 1024 * 1024;

    static final long DEFAULT_TTL_SECONDS = 900L;

    /** FM doc section 7 NFR: presign expiry <= 15 min; the clamp ceiling. */
    static final long MAX_TTL_SECONDS = 900L;

    /** Generated-key file-name cap (keeps prefix + UUID + name inside the S3 key limit). */
    static final int MAX_FILE_NAME_LENGTH = 200;

    private static final Pattern CONTROL = Pattern.compile("[\\x00-\\x1f\\x7f]");

    private final StorageProfiles profiles;
    private final com.bb_docs.hermitix.server.api.spi.StorageProfiles spi;
    private final long ttlSeconds;

    public FmTransferService(StorageProfiles profiles, PluginContext ctx) {
        this.profiles = profiles;
        this.spi = new StorageProfilesService(profiles);
        this.ttlSeconds = clampTtl(configuredTtl(ctx));
    }

    /** Clamp a requested TTL into [1, MAX_TTL_SECONDS] (NFR: never above 15 min). */
    static long clampTtl(long requested) {
        return Math.max(1L, Math.min(requested, MAX_TTL_SECONDS));
    }

    private static long configuredTtl(PluginContext ctx) {
        try {
            String raw = ctx.config().get(ctx.pluginId(), "fm.presign-ttl-seconds",
                    String.valueOf(DEFAULT_TTL_SECONDS));
            return Long.parseLong(raw.trim());
        } catch (Exception ignored) {
            return DEFAULT_TTL_SECONDS;
        }
    }

    /** Issue a presigned PUT credential (FM-G02). Returns {key,bucket,profileId,url,method,expiresIn,expiresAt}. */
    public Map<String, Object> uploadUrl(String profileId, String bucketRaw, String prefixRaw,
                                        String fileName, String keyRaw, Long fileSize) {
        FmScope.Resolved scope = FmScope.resolve(profiles, profileId, bucketRaw);
        StorageProfile profile = scope.profile();
        String prefix = FmKeys.requirePrefix(prefixRaw, "prefix");
        if (prefix.isEmpty()) {
            throw ApiException.badRequest("prefix must not be empty (upload target prefix)");
        }
        if (fileSize != null && fileSize > MAX_SINGLE_PUT_BYTES) {
            throw ApiException.badRequest("file exceeds the 2GB single-PUT limit (multipart upload is deferred): " + fileSize);
        }
        String key = keyRaw != null && !keyRaw.isBlank()
                ? explicitKey(prefix, keyRaw)
                : generatedKey(prefix, fileName);
        StorageAccess access = spi.access(FmScope.FM_DOMAIN, profile.getId());
        String url = access.presignPut(key, ttlSeconds);
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("key", key);
        out.put("bucket", scope.bucket());
        out.put("profileId", profile.getId());
        out.put("url", url);
        out.put("method", "PUT");
        out.put("expiresIn", ttlSeconds);
        out.put("expiresAt", Instant.now().plusSeconds(ttlSeconds).toString());
        return out;
    }

    /** Issue a presigned GET credential (FM-G03, Range-friendly: S3 native Range on GET). */
    public Map<String, Object> downloadUrl(String profileId, String bucketRaw, String rawKey) {
        FmScope.Resolved scope = FmScope.resolve(profiles, profileId, bucketRaw);
        StorageProfile profile = scope.profile();
        String key = FmKeys.requireKey(rawKey, "key");
        StorageAccess access = spi.access(FmScope.FM_DOMAIN, profile.getId());
        String url = access.presignGet(key, ttlSeconds);
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("key", key);
        out.put("bucket", scope.bucket());
        out.put("profileId", profile.getId());
        out.put("url", url);
        out.put("method", "GET");
        out.put("expiresIn", ttlSeconds);
        out.put("expiresAt", Instant.now().plusSeconds(ttlSeconds).toString());
        return out;
    }

    private static String explicitKey(String prefix, String keyRaw) {
        String key = FmKeys.requireKey(keyRaw, "key");
        if (!key.startsWith(prefix)) {
            throw ApiException.badRequest("key must live under the requested prefix: key=" + key
                    + " prefix=" + prefix);
        }
        return key;
    }

    private static String generatedKey(String prefix, String fileName) {
        String safe = fileName == null || fileName.isBlank() ? null : sanitizeFileName(fileName);
        String key = prefix + UUID.randomUUID() + (safe == null ? "" : "-" + safe);
        return FmKeys.requireKey(key, "key");
    }

    private static String sanitizeFileName(String raw) {
        String name = raw.trim();
        if (name.isEmpty()) {
            throw ApiException.badRequest("fileName must not be empty");
        }
        if (name.contains("/") || name.contains("\\") || name.contains("..") || name.equals(".")
                || CONTROL.matcher(name).find()) {
            throw ApiException.badRequest("fileName contains unsafe characters (path separators, '..', control chars): " + name);
        }
        if (name.length() > MAX_FILE_NAME_LENGTH) {
            throw ApiException.badRequest("fileName exceeds " + MAX_FILE_NAME_LENGTH + " characters");
        }
        return name;
    }
}

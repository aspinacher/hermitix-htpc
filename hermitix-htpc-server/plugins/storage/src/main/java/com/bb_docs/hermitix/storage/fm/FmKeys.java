package com.bb_docs.hermitix.storage.fm;

import com.bb_docs.hermitix.server.api.http.ApiException;

import java.util.regex.Pattern;

/**
 * FM 对象键/前缀安全校验（文件管理域 P1 批）。
 *
 * <p>纪律来源：需求文档 §7 安全「路径穿越防护（prefix/key 注入校验，`..`/绝对路径/反斜杠归一）」；
 * 判据惯例对齐 server-api Names（拒控制字符），但 S3 键合法包含 `/`（层级分隔），故独立校验：
 * 拒 `..` 路径段、反斜杠、控制字符、前导 `/`、空段连续（`//`）、保留前缀 {@value #TRASH_ROOT}。
 * ASCII-only on purpose: keep this file encoding-proof.
 */
public final class FmKeys {

    /** Reserved internal prefix for trash tombstone objects (never user-visible). */
    public static final String TRASH_ROOT = ".fm-trash/";

    /** S3 object key limit (bytes); oversized keys are rejected with 400. */
    public static final int MAX_KEY_BYTES = 1024;

    private static final Pattern CONTROL = Pattern.compile("[\\x00-\\x1f\\x7f]");

    private FmKeys() {
    }

    /** Validate an object key; throws 400 BAD_REQUEST on any unsafe shape. Returns trimmed key. */
    public static String requireKey(String raw, String what) {
        if (raw == null || raw.isBlank()) {
            throw ApiException.badRequest(what + " must not be empty");
        }
        String key = raw.trim();
        checkCommon(key, what);
        if (key.endsWith("/")) {
            throw ApiException.badRequest(what + " must not end with '/' (use prefix creation): " + key);
        }
        for (String seg : key.split("/", -1)) {
            if (seg.isEmpty()) {
                throw ApiException.badRequest(what + " contains empty path segment ('//'): " + key);
            }
        }
        return key;
    }

    /** Validate a prefix; returns normalized prefix (trailing '/' ensured; null/"" stay ""). */
    public static String requirePrefix(String raw, String what) {
        if (raw == null) {
            return "";
        }
        String prefix = raw.trim();
        if (prefix.isEmpty()) {
            return "";
        }
        checkCommon(prefix, what);
        if (prefix.endsWith("/")) {
            prefix = prefix.substring(0, prefix.length() - 1);
        }
        for (String seg : prefix.split("/", -1)) {
            if (seg.isEmpty()) {
                throw ApiException.badRequest(what + " contains empty path segment ('//'): " + raw);
            }
        }
        return prefix + "/";
    }

    /** Reject keys under the reserved trash root (tombstones are internal). */
    public static void rejectTrashRoot(String key, String what) {
        if (key.startsWith(TRASH_ROOT)) {
            throw ApiException.badRequest(what + " uses reserved trash prefix '" + TRASH_ROOT + "': " + key);
        }
    }

    /** Tombstone key for a recycle entry: TRASH_ROOT + recycleId + / + originalKey. */
    public static String trashKey(String recycleId, String objectKey) {
        return TRASH_ROOT + recycleId + "/" + objectKey;
    }

    /** True when a key lives under the reserved trash root (excluded from browse/usage). */
    public static boolean isTrashKey(String key) {
        return key != null && key.startsWith(TRASH_ROOT);
    }

    /** Base name of a key (after the last '/'). */
    public static String baseName(String key) {
        int i = key.lastIndexOf('/');
        return i < 0 ? key : key.substring(i + 1);
    }

    /** Parent prefix of a key ("" when key has no '/'); always ends with '/' when non-empty. */
    public static String parentPrefix(String key) {
        int i = key.lastIndexOf('/');
        return i < 0 ? "" : key.substring(0, i + 1);
    }

    /**
     * Q-FM-9 incremental suffix: photo.jpg -> photo-1.jpg, dir/a.tar.gz -> dir/a.tar-1.gz
     * (inserted before the LAST dot, same convention as extension()), no-extension photo -> photo-1.
     * Used when a restore target key is occupied.
     */
    public static String withSuffix(String key, int n) {
        String base = baseName(key);
        String parent = parentPrefix(key);
        int dot = base.lastIndexOf('.');
        if (dot > 0) {
            return parent + base.substring(0, dot) + "-" + n + base.substring(dot);
        }
        return parent + base + "-" + n;
    }

    /** File extension in lower case without dot, or "" when none (FM-22 type filter basis). */
    public static String extension(String key) {
        String base = baseName(key);
        int dot = base.lastIndexOf('.');
        return dot > 0 ? base.substring(dot + 1).toLowerCase(java.util.Locale.ROOT) : "";
    }

    private static void checkCommon(String value, String what) {
        if (CONTROL.matcher(value).find()) {
            throw ApiException.badRequest(what + " contains control characters: " + value);
        }
        if (value.indexOf('\\') >= 0) {
            throw ApiException.badRequest(what + " must not contain backslash: " + value);
        }
        if (value.startsWith("/")) {
            throw ApiException.badRequest(what + " must not start with '/': " + value);
        }
        for (String seg : value.split("/", -1)) {
            if (seg.equals("..") || seg.equals(".")) {
                throw ApiException.badRequest(what + " contains traversal segment '..' or '.': " + value);
            }
        }
        if (value.getBytes(java.nio.charset.StandardCharsets.UTF_8).length > MAX_KEY_BYTES) {
            throw ApiException.badRequest(what + " exceeds 1024-byte S3 key limit: " + value);
        }
        rejectTrashRoot(value, what);
    }
}

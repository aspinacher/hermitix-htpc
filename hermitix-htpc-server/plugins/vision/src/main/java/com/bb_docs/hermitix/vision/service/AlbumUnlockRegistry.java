package com.bb_docs.hermitix.vision.service;

/**
 * 第238轮·§3 相册解锁令牌（**薄委托**：第239轮逻辑上移 server-api SpaceUnlockRegistry，
 * 供五域共用；本类保留 vision 侧的原调用点与键前缀 "vision:album:"）。
 */
public final class AlbumUnlockRegistry {

    private static final String PREFIX = "vision:album:";

    private AlbumUnlockRegistry() {
    }

    public static long TTL_SECONDS() {
        return com.bb_docs.hermitix.server.api.security.SpaceUnlockRegistry.TTL_SECONDS;
    }

    public static String issue(String albumId) {
        return com.bb_docs.hermitix.server.api.security.SpaceUnlockRegistry.issue(PREFIX + albumId);
    }

    public static boolean valid(String albumId, String token) {
        return com.bb_docs.hermitix.server.api.security.SpaceUnlockRegistry.valid(PREFIX + albumId, token);
    }

    public static void revoke(String albumId) {
        com.bb_docs.hermitix.server.api.security.SpaceUnlockRegistry.revoke(PREFIX + albumId);
    }

    public static void clear() {
        com.bb_docs.hermitix.server.api.security.SpaceUnlockRegistry.clear();
    }
}
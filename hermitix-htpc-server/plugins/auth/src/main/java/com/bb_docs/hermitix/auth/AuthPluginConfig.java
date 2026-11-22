package com.bb_docs.hermitix.auth;

import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import com.bb_docs.hermitix.server.api.spi.ConfigService;

import java.util.Objects;
import java.util.Optional;

/**
 * auth-plugin 配置（命名空间 ctx.pluginId()=auth-plugin，键名连字符风格兼容驼峰，同 CP-3 DataPluginConfig）：
 * jwt-secret（必填，L-12 强制注入无默认）/ access-ttl-minutes(30) / refresh-ttl-days(14) /
 * registration-open(true) / pair-ttl-seconds(60) / pair-rate-limit(10 次/分) / remember-days(30)。
 */
record AuthPluginConfig(
        String jwtSecret,
        long accessTtlMinutes,
        long refreshTtlDays,
        boolean registrationOpen,
        int pairTtlSeconds,
        int pairRateLimitPerMinute,
        int loginRateLimitPerMinute,
        int registerRateLimitPerMinute,
        int rememberDays) {

    static AuthPluginConfig load(ConfigService config, String pluginId) {
        Objects.requireNonNull(config, "config");
        String namespace = pluginId == null || pluginId.isBlank() ? AuthPlugin.PLUGIN_ID : pluginId;
        String secret = lookup(config, namespace, "jwt-secret", "jwtSecret", "jwt.secret");
        if (secret == null || secret.isBlank()) {
            throw new ApiException(ErrorCode.INTERNAL,
                    "auth-plugin: 缺少必填配置 jwt-secret（plugins." + namespace + ".jwt-secret）");
        }
        return new AuthPluginConfig(
                secret.trim(),
                number(config, namespace, "access-ttl-minutes", "accessTtlMinutes", 30L),
                number(config, namespace, "refresh-ttl-days", "refreshTtlDays", 14L),
                bool(config, namespace, "registration-open", "registrationOpen", true),
                integer(config, namespace, "pair-ttl-seconds", "pairTtlSeconds", 60),
                integer(config, namespace, "pair-rate-limit", "pairRateLimit", 10),
                integer(config, namespace, "login-rate-limit", "loginRateLimit", 20),
                integer(config, namespace, "register-rate-limit", "registerRateLimit", 5),
                integer(config, namespace, "remember-days", "rememberDays", 30));
    }

    private static String lookup(ConfigService config, String namespace, String... keys) {
        for (String key : keys) {
            Optional<String> found = config.get(namespace, key);
            if (found.isPresent() && !found.get().isBlank()) {
                return found.get().trim();
            }
        }
        return null;
    }

    private static long number(ConfigService config, String namespace, String key, String camelKey, long fallback) {
        String raw = lookup(config, namespace, key, camelKey);
        return raw == null ? fallback : parseLong(raw, key);
    }

    private static int integer(ConfigService config, String namespace, String key, String camelKey, int fallback) {
        String raw = lookup(config, namespace, key, camelKey);
        return raw == null ? fallback : (int) parseLong(raw, key);
    }

    private static long parseLong(String raw, String key) {
        try {
            return Long.parseLong(raw);
        } catch (NumberFormatException failure) {
            throw new ApiException(ErrorCode.INTERNAL, "auth-plugin: 配置 " + key + " 非法: " + raw, failure);
        }
    }

    private static boolean bool(ConfigService config, String namespace, String key, String camelKey, boolean fallback) {
        String raw = lookup(config, namespace, key, camelKey);
        if (raw == null) {
            return fallback;
        }
        String normalized = raw.trim().toLowerCase(java.util.Locale.ROOT);
        if ("true".equals(normalized) || "yes".equals(normalized) || "on".equals(normalized) || "1".equals(normalized)) {
            return true;
        }
        if ("false".equals(normalized) || "no".equals(normalized) || "off".equals(normalized) || "0".equals(normalized)) {
            return false;
        }
        throw new ApiException(ErrorCode.INTERNAL, "auth-plugin: 配置 " + key + " 非法布尔值: " + raw);
    }
}

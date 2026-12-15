package com.bb_docs.hermitix.lobby.service;

import com.bb_docs.hermitix.server.api.spi.ConfigService;

import java.util.Map;

/** lobby-plugin ROM 段配置（命名空间 plugins.lobby-plugin.*；语义照 BookConfig/media 惯例）。 */
public final class LobbyRomConfig {

    private final Map<String, String> settings;

    private LobbyRomConfig(Map<String, String> settings) {
        this.settings = settings == null ? Map.of() : settings;
    }

    public static LobbyRomConfig empty() {
        return new LobbyRomConfig(Map.of());
    }

    /** 已知配置键（namespace() 之外的逐键回退清单，见 load() 注释）。 */
    private static final java.util.List<String> KNOWN_KEYS = java.util.List.of(
            "upload.max-bytes", "rom.prefix",
            "s3.endpoint", "s3.public-endpoint", "s3.region", "s3.bucket",
            "s3.access-key", "s3.secret-key", "s3.path-style", "s3.presign-ttl-seconds");

    public static LobbyRomConfig load(ConfigService config, String pluginId) {
        if (config == null) return empty();
        // 2026-12-15 dev01 实证陷阱：YamlConfigService.namespace() 只枚举 yml 键，env 覆盖仅作用于
        // yml 已声明的键——容器内 yml 缺 lobby s3 段时，PLUGINS_LOBBY_PLUGIN_S3_* 纯 env 注入对
        // namespace() 不可见，端点落回代码默认 localhost:9000（ROM 上传 500 根因之一）。
        // 故对已知键再走一次单键 get()（该路径 env 优先）兜底；yml 值优先于代码默认，env 兜底 yml 缺失。
        java.util.Map<String, String> merged = new java.util.LinkedHashMap<>(config.namespace(pluginId));
        for (String key : KNOWN_KEYS) {
            if (!merged.containsKey(key)) {
                config.get(pluginId, key).ifPresent(v -> merged.put(key, v));
            }
        }
        return new LobbyRomConfig(merged);
    }

    public String str(String key, String def) {
        String v = settings.get(key);
        return v == null || v.isBlank() ? def : v.trim();
    }

    public long l(String key, long def) {
        try {
            return Long.parseLong(str(key, String.valueOf(def)).trim());
        } catch (NumberFormatException failure) {
            return def;
        }
    }

    /** 单个 ROM 上传上限（默认 512MB，契约六节）。 */
    public long uploadMaxBytes() { return l("upload.max-bytes", 536870912L); }

    public String romPrefix() { return str("rom.prefix", "roms/"); }

    public String s3Endpoint() { return str("s3.endpoint", "http://localhost:9000"); }

    public String s3PublicEndpoint() {
        String v = str("s3.public-endpoint", "");
        return v.isBlank() ? s3Endpoint() : v;
    }

    public String s3Region() { return str("s3.region", "us-east-1"); }
    public String s3Bucket() { return str("s3.bucket", "hermitix-media"); }
    public String s3AccessKey() { return str("s3.access-key", "minioadmin"); }
    public String s3SecretKey() { return str("s3.secret-key", "minioadmin"); }
    public boolean s3PathStyle() { return Boolean.parseBoolean(str("s3.path-style", "true")); }
    public long s3PresignTtl() { return l("s3.presign-ttl-seconds", 900L); }
}

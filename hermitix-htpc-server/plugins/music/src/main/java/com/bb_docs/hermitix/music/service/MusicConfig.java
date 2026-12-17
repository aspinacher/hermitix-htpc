package com.bb_docs.hermitix.music.service;

import com.bb_docs.hermitix.server.api.spi.ConfigService;

import java.util.Map;

/** music-plugin 配置（插件命名空间由 ctx.pluginId() 决定；语义对齐 media 惯例）。 */
public final class MusicConfig {

    private final Map<String, String> settings;

    private MusicConfig(Map<String, String> settings) {
        this.settings = settings == null ? Map.of() : settings;
    }

    public static MusicConfig empty() {
        return new MusicConfig(Map.of());
    }

    public static MusicConfig load(ConfigService config, String pluginId) {
        return config == null ? empty() : new MusicConfig(config.namespace(pluginId));
    }

    public String str(String key, String def) {
        String v = settings.get(key);
        return v == null || v.isBlank() ? def : v.trim();
    }

    public int i(String key, int def) {
        try {
            return Integer.parseInt(str(key, String.valueOf(def)).trim());
        } catch (NumberFormatException e) {
            return def;
        }
    }

    public long l(String key, long def) {
        try {
            return Long.parseLong(str(key, String.valueOf(def)).trim());
        } catch (NumberFormatException e) {
            return def;
        }
    }

    public boolean authRequired() { return Boolean.parseBoolean(str("auth.required", "true")); }

    public int scanMaxObjects() { return i("scan.max-objects", 2000); }

    /** 音乐库对象键前缀（约定 <prefix>/<artist>/<album>/<file>） */
    public String musicPrefix() { return str("music.prefix", "music/"); }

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

    /** 第279轮·BE-02：时长补全 ffprobe 路径（与 media probe.ffprobe 同口径：配置项 + PATH 查找；不安装任何东西）。 */
    public String ffprobePath() { return str("probe.ffprobe", "ffprobe"); }
}

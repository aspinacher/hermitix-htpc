package com.bb_docs.hermitix.vision.service;

import com.bb_docs.hermitix.server.api.spi.ConfigService;

import java.util.Map;

/** vision-plugin 配置（命名空间由 ctx.pluginId() 决定；语义对齐 media/music 惯例）。 */
public final class VisionConfig {

    private final Map<String, String> settings;

    private VisionConfig(Map<String, String> settings) {
        this.settings = settings == null ? Map.of() : settings;
    }

    public static VisionConfig empty() {
        return new VisionConfig(Map.of());
    }

    public static VisionConfig load(ConfigService config, String pluginId) {
        return config == null ? empty() : new VisionConfig(config.namespace(pluginId));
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

    /** 上传大小上限（与 book/docs 的 upload.max-bytes 约定一致；此前键名 uploadMaxBytes 无法经 yml 覆盖） */
    public long uploadMaxBytes() { return l("upload.max-bytes", 52428800L); }

    /** 照片库对象键前缀 */
    public String visionPrefix() { return str("vision.prefix", "photos/"); }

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

    /** VIS-35：到期清理调度间隔（小时；≤0 禁用调度——GET /trash 惰性清理仍生效）。 */
    public int trashPurgeIntervalHours() { return i("trash.purge-interval-hours", 24); }
}

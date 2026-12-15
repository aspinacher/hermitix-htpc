package com.bb_docs.hermitix.docs.service;

import com.bb_docs.hermitix.server.api.spi.ConfigService;

import java.util.Map;

/** docs-plugin 配置（命名空间由 ctx.pluginId() 决定；语义对齐既有域惯例）。 */
public final class DocsConfig {

    private final Map<String, String> settings;

    private DocsConfig(Map<String, String> settings) {
        this.settings = settings == null ? Map.of() : settings;
    }

    public static DocsConfig empty() {
        return new DocsConfig(Map.of());
    }

    public static DocsConfig load(ConfigService config, String pluginId) {
        return config == null ? empty() : new DocsConfig(config.namespace(pluginId));
    }

    public String str(String key, String def) {
        String v = settings.get(key);
        return v == null || v.isBlank() ? def : v.trim();
    }

    public long l(String key, long def) {
        try {
            return Long.parseLong(str(key, String.valueOf(def)).trim());
        } catch (NumberFormatException e) {
            return def;
        }
    }

    public long uploadMaxBytes() { return l("upload.max-bytes", 52428800L); }

    /** OFF-25 回收站保留天数（默认 30=PM Q-OFF-1 客户端口径/任务回落先例；架构卷 60 天数字待终裁后可配置切换）。 */
    public int trashRetentionDays() {
        return (int) l("trash.retention-days", 30L);
    }

    /** 回收站到期自动清理间隔（小时；<=0 停用定时任务）。对齐 vision trash.purge-interval-hours。 */
    public int trashPurgeIntervalHours() {
        return (int) l("trash.purge-interval-hours", 24L);
    }

    public String docsPrefix() { return str("docs.prefix", "docs/"); }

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

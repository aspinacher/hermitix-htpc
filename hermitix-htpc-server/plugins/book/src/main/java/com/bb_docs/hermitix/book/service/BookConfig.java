package com.bb_docs.hermitix.book.service;

import com.bb_docs.hermitix.server.api.spi.ConfigService;

import java.util.Map;

/** book-plugin 配置（命名空间由 ctx.pluginId() 决定；语义对齐 media/music/vision 惯例）。 */
public final class BookConfig {

    private final Map<String, String> settings;

    private BookConfig(Map<String, String> settings) {
        this.settings = settings == null ? Map.of() : settings;
    }

    public static BookConfig empty() {
        return new BookConfig(Map.of());
    }

    public static BookConfig load(ConfigService config, String pluginId) {
        return config == null ? empty() : new BookConfig(config.namespace(pluginId));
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

    /** 单本上传上限（默认 100MB） */
    public long uploadMaxBytes() { return l("upload.max-bytes", 104857600L); }

    public String bookPrefix() { return str("book.prefix", "books/"); }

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

    /** BOO-21 有声书章节探测：ffprobe 路径（media 域 Q-P17c 同口径：配置项 + PATH 查找，不安装任何东西）。 */
    public String ffprobePath() { return str("probe.ffprobe", "ffprobe"); }

    /** 探测结果进程内缓存 TTL（秒；0=关闭，默认 300，对齐 media 的 probe.cache-ttl-seconds）。 */
    public long probeCacheTtlSeconds() { return l("probe.cache-ttl-seconds", 300L); }
}

package com.bb_docs.hermitix.media.service;

import com.bb_docs.hermitix.server.api.spi.ConfigService;

import java.util.Locale;
import java.util.Map;
import java.util.Optional;

/**
 * media-plugin 配置（插件命名空间由 ctx.pluginId() 决定）。
 *
 * <p>M-1 修复：db-url 默认值带全参数（sslMode=PREFERRED/allowPublicKeyRetrieval 与 compose 一致；
 * 连接器 26.x 默认 sslMode=REQUIRED，本地/自托管 MySQL 未开 SSL 时会握手失败）。
 * <p>M-6 修复：s3-public-endpoint 显式配置 + 启动可达性校验（缺失 WARN 且回落 s3-endpoint）。
 */
public final class MediaPluginConfig {

    /** M-1：默认连接串全参数（与 compose DB_URL 一致） */
    public static final String DEFAULT_DB_URL =
            "jdbc:mysql://localhost:3306/hermitix_media?useUnicode=true&characterEncoding=utf8"
                    + "&serverTimezone=Asia/Shanghai&rewriteBatchedStatements=true"
                    + "&sslMode=PREFERRED&allowPublicKeyRetrieval=true";

    private final Map<String, String> settings;

    private MediaPluginConfig(Map<String, String> settings) {
        this.settings = settings;
    }

    /** 空配置（测试/默认值场景） */
    public static MediaPluginConfig empty() {
        return new MediaPluginConfig(Map.of());
    }

    public static MediaPluginConfig of(Map<String, String> settings) {
        return new MediaPluginConfig(settings == null ? Map.of() : settings);
    }

    public static MediaPluginConfig load(ConfigService config, String pluginId) {
        if (config == null) {
            return empty();
        }
        return new MediaPluginConfig(config.namespace(pluginId));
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

    public boolean bool(String key, boolean def) {
        return Boolean.parseBoolean(str(key, String.valueOf(def)));
    }

    // ---------- 访问控制 ----------

    /** 是否校验 access_token（局域网自用可关；关闭后 media 受保护路由不带 guard 中间件） */
    public boolean authRequired() { return bool("auth.required", true); }

    // ---------- 库扫描 ----------

    public int scanLimit() { return i("scan.max-objects", 2000); }

    // ---------- S3 对象存储 ----------

    public String s3Endpoint() { return str("s3.endpoint", "http://localhost:9000"); }

    /**
     * 生成给客户端访问用的「对外可达」对象存储地址（预签名直链用）。
     * 留空 = 与 s3.endpoint 一致（兼容旧行为）；缺失时启动 WARN（M-6）。
     */
    public String s3PublicEndpoint() {
        String v = str("s3.public-endpoint", "");
        return v.isBlank() ? s3Endpoint() : v;
    }

    public boolean s3PublicEndpointConfigured() {
        String v = settings.get("s3.public-endpoint");
        return v != null && !v.isBlank();
    }

    public String s3Region() { return str("s3.region", "us-east-1"); }
    public String s3Bucket() { return str("s3.bucket", "hermitix-media"); }
    public String s3AccessKey() { return str("s3.access-key", "minioadmin"); }
    public String s3SecretKey() { return str("s3.secret-key", "minioadmin"); }
    public boolean s3PathStyle() { return bool("s3.path-style", true); }
    public long s3PresignTtl() { return l("s3.presign-ttl-seconds", 900L); }
    public String s3VideoPrefix() { return str("s3.video-prefix", "videos/"); }

    // ---------- 转码 ----------

    public int transcodeWorkers() { return i("transcode.workers", 2); }
    public String ffmpegPath() { return str("transcode.ffmpeg", "ffmpeg"); }

    /** Q-P17c：ffprobe 路径（媒体探测用；与 ffmpeg 同口径：配置项 + PATH 查找，**不安装任何东西**）。 */
    public String ffprobePath() { return str("probe.ffprobe", "ffprobe"); }

    /** Q-P17c-C: probe cache TTL in seconds (0 disables caching; default 300). */
    public long probeCacheTtlSeconds() { return l("probe.cache-ttl-seconds", 300L); }
    // 转码工作目录（2026-11-29 硬规则：禁写 C 盘临时目录——旧默认 /tmp/hermitix-transcode
    // 作废；默认落服务端工作目录下 data/transcode（部署于 D 盘），部署方亦可显式指定非 C 盘路径）
    public String transcodeWorkdir() { return str("transcode.workdir", "data/transcode"); }

    // ---------- SE-9 自动转码定时任务 ----------

    public boolean transcodeAutoEnabled() { return bool("transcode.auto-enabled", true); }
    public long transcodeAutoIntervalSeconds() { return l("transcode.auto-interval-seconds", 300L); }
    public String transcodeAutoProfile() { return str("transcode.auto-profile", "hls_720"); }


    // ---------- 元数据 ----------

    public String tmdbApiKey() { return str("tmdb.api-key", ""); }
    public String tmdbBaseUrl() { return str("tmdb.base-url", "https://api.themoviedb.org/3"); }

    /** 配置源只读视图（启动校验/健康探针用） */
    public Map<String, String> settings() {
        return settings;
    }

    static Optional<String> lookup(ConfigService config, String namespace, String key) {
        return config == null ? Optional.empty() : config.get(namespace, key);
    }

    static String normalizeKey(String key) {
        return key.toLowerCase(Locale.ROOT);
    }
}

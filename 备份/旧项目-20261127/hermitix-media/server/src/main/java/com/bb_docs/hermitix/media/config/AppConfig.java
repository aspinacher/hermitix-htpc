package com.bb_docs.hermitix.media.config;

import java.io.IOException;
import java.io.InputStream;
import java.util.Locale;
import java.util.Properties;

/**
 * 配置加载：读取 classpath 下 application.properties，
 * 同名环境变量优先（变量名 = 配置键的 . 与 - 都换成 _ 并大写，如 db.url -> DB_URL、
 * s3.public-endpoint -> S3_PUBLIC_ENDPOINT）。横线也必须转换，否则含横线的键
 * 会得到 S3_X-Y 这类不是合法环境变量名的形式，事实上无法通过环境变量覆盖。
 */
public final class AppConfig {

    private final Properties props;

    private AppConfig(Properties props) {
        this.props = props;
    }

    public static AppConfig load() {
        Properties p = new Properties();
        try (InputStream in = AppConfig.class.getClassLoader().getResourceAsStream("application.properties")) {
            if (in != null) {
                p.load(in);
            }
        } catch (IOException e) {
            System.err.println("读取 application.properties 失败，使用默认值: " + e.getMessage());
        }
        return new AppConfig(p);
    }

    public String str(String key, String def) {
        // 点与横线都换成下划线：否则 s3.public-endpoint 会变成 S3_PUBLIC-ENDPOINT，
        // 这不是合法的环境变量名，用户事实上无法通过环境变量覆盖该配置。
        String envKey = key.replace('.', '_').replace('-', '_').toUpperCase(Locale.ROOT);
        String env = System.getenv(envKey);
        if (env != null && !env.isBlank()) {
            return env;
        }
        return props.getProperty(key, def);
    }

    public int i(String key, int def) {
        try {
            return Integer.parseInt(str(key, String.valueOf(def)).trim());
        } catch (NumberFormatException e) {
            return def;
        }
    }

    public boolean bool(String key, boolean def) {
        return Boolean.parseBoolean(str(key, String.valueOf(def)));
    }

    public long l(String key, long def) {
        try {
            return Long.parseLong(str(key, String.valueOf(def)).trim());
        } catch (NumberFormatException e) {
            return def;
        }
    }

    // ---------- 服务 ----------
    public int serverPort() { return i("server.port", 8080); }
    public int ioThreads() { return i("server.ioThreads", 8); }

    // ---------- MySQL ----------
    // 默认值带 sslMode=PREFERRED：连接器 26.x 默认 REQUIRED，未开 SSL 的服务端会握手失败
    public String dbUrl() { return str("db.url", "jdbc:mysql://localhost:3306/hermitix_media?useSSL=false&serverTimezone=Asia/Shanghai"); }
    public String dbUser() { return str("db.username", "root"); }
    public String dbPass() { return str("db.password", ""); }
    public int dbPoolMaxActive() { return i("db.poolMaxActive", 10); }
    public int dbPoolMaxIdle() { return i("db.poolMaxIdle", 5); }
    public int dbPoolPingQuerySeconds() { return i("db.poolPingSeconds", 60); }

    // ---------- Redis ----------
    public String redisHost() { return str("redis.host", "localhost"); }
    public int redisPort() { return i("redis.port", 6379); }

    // ---------- 访问控制 ----------
    /** 是否校验 access_token（局域网自用可关，见 AUTH_REQUIRED） */
    public boolean authRequired() { return bool("auth.required", true); }

    // ---------- 扫码配对 ----------
    /** 配对有效期秒数（默认 60；对标 RFC 8628 expires_in，手机掏出扫码场景可调大到 300 量级） */
    public int pairTtlSeconds() { return i("auth.pair-ttl-seconds", 60); }
    /** 同一 IP 每分钟 bind 尝试上限（含失败），0 = 不限；超限返回 429 */
    public int pairBindLimitPerMin() { return i("auth.pair-bind-limit", 10); }
    /** 同一 IP 每分钟创建配对上限，0 = 不限；超限返回 429 */
    public int pairCreateLimitPerMin() { return i("auth.pair-create-limit", 20); }
    // ---------- 库扫描 ----------
    public int scanLimit() { return i("scan.max-objects", 2000); }

    // ---------- S3 对象存储 ----------
    public String s3Endpoint() { return str("s3.endpoint", "http://localhost:9000"); }

    /**
     * 生成给客户端访问用的「对外可达」对象存储地址（预签名直链用）。
     *
     * <p>服务端自用的 s3.endpoint 未必对客户端可达（例如容器内 localhost、反代后的内网地址），
     * 而预签名 URL 会把端点写死进签名里，客户端拿到的就是不可达地址。
     * 因此拆开两个配置：缺省为空表示与 s3.endpoint 一致（兼容旧行为）。
     */
    public String s3PublicEndpoint() {
        String v = str("s3.public-endpoint", "");
        return v.isBlank() ? s3Endpoint() : v.trim();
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
    public String transcodeWorkdir() { return str("transcode.workdir", "/tmp/hermitix-transcode"); }

    // ---------- 元数据 ----------
    public String tmdbApiKey() { return str("tmdb.api-key", ""); }
    public String tmdbBaseUrl() { return str("tmdb.base-url", "https://api.themoviedb.org/3"); }

    // ---------- 自动发现 ----------
    public boolean discoveryEnabled() { return bool("discovery.enabled", true); }
    public String discoveryName() { return str("discovery.service-name", "hermitix-media"); }
    public String discoveryType() { return str("discovery.service-type", "_hermitix-media._tcp.local."); }
}
package com.bb_docs.hermitix.server.config;

/// 环境变量驱动配置（无 Spring）。
public record Config(
    int serverPort,
    int mdnsPublicPort,
    String dbUrl,
    String dbUser,
    String dbPassword,
    String jwtSecret,
    long jwtAccessTtlSecs,
    long jwtRefreshTtlSecs,
    int rateLimitCapacity,
    boolean flywayEnabled,
    String packagesDir
) {
    public static Config fromEnv() {
        return new Config(
            Integer.parseInt(env("SERVER_PORT", "8080")),
            Integer.parseInt(env("HERMIT_DISCOVERY_PUBLICPORT", "0")),
            env("HERMITIX_DB_URL", "jdbc:mysql://mysql:3306/hermit?useSSL=false&allowPublicKeyRetrieval=true"),
            env("HERMITIX_DB_USER", "hermit"),
            env("HERMITIX_DB_PASSWORD", "hermit"),
            env("HERMIT_JWT_SECRET", "hermitix-lobby-dev-secret-please-change-in-production-0123456789"),
            Long.parseLong(env("HERMIT_JWT_ACCESS_TTL", "3600")),
            Long.parseLong(env("HERMIT_JWT_REFRESH_TTL", "2592000")),
            Integer.parseInt(env("HERMIT_RATELIMIT_CAPACITY", "120")),
            Boolean.parseBoolean(env("HERMIT_FLYWAY", "true")),
            env("HERMITIX_PACKAGES_DIR", "./data/packages")
        );
    }

    private static String env(String key, String def) {
        String v = System.getenv(key);
        return v == null || v.isEmpty() ? def : v;
    }
}
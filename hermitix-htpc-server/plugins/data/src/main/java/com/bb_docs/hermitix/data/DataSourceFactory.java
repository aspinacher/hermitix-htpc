package com.bb_docs.hermitix.data;

import com.zaxxer.hikari.HikariConfig;
import com.zaxxer.hikari.HikariDataSource;

/**
 * HikariCP 数据源工厂（FP-C31）。参数可配，未提供时取保守默认值：
 * 连接池上限 10、池名 hermitix-data、连接超时 30s。
 */
public final class DataSourceFactory {

    public static final String DEFAULT_POOL_NAME = "hermitix-data";

    public static final int DEFAULT_MAX_POOL_SIZE = 10;

    public static final long DEFAULT_CONNECTION_TIMEOUT_MS = 30_000L;

    private DataSourceFactory() {
    }

    public static HikariDataSource create(String jdbcUrl, String username, String password,
            String driverClassName, String poolName, int maximumPoolSize) {
        if (jdbcUrl == null || jdbcUrl.isBlank()) {
            throw new IllegalArgumentException("data-plugin: jdbcUrl 不可为空");
        }
        if (maximumPoolSize < 1) {
            throw new IllegalArgumentException("data-plugin: maximumPoolSize 必须 >= 1，当前 " + maximumPoolSize);
        }
        HikariConfig config = new HikariConfig();
        config.setJdbcUrl(jdbcUrl.trim());
        if (username != null && !username.isBlank()) {
            config.setUsername(username);
        }
        if (password != null && !password.isBlank()) {
            config.setPassword(password);
        }
        if (driverClassName != null && !driverClassName.isBlank()) {
            config.setDriverClassName(driverClassName.trim());
        }
        config.setPoolName(poolName == null || poolName.isBlank() ? DEFAULT_POOL_NAME : poolName.trim());
        config.setMaximumPoolSize(maximumPoolSize);
        return new HikariDataSource(config);
    }

    public static HikariDataSource create(DataPluginConfig settings) {
        return create(settings.jdbcUrl(), settings.username(), settings.password(),
                settings.driverClassName(), settings.poolName(), settings.maximumPoolSize());
    }
}

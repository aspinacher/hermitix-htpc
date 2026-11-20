package com.bb_docs.hermitix.data;

import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import com.bb_docs.hermitix.server.api.spi.ConfigService;

import java.util.ArrayList;
import java.util.List;
import java.util.Objects;
import java.util.Optional;

/**
 * data-plugin 配置（插件命名空间由 ctx.pluginId() 决定；键名连字符风格，兼容驼峰）：
 * jdbc-url（必填）/ jdbc-username / jdbc-password / jdbc-driver-class /
 * pool-name / pool-maximum-size（默认 10）/ flyway-locations（逗号分隔）/ flyway-history-table。
 */
public record DataPluginConfig(
        String jdbcUrl,
        String username,
        String password,
        String driverClassName,
        String poolName,
        int maximumPoolSize,
        List<String> flywayLocations,
        String flywayHistoryTable) {

    public static DataPluginConfig of(String jdbcUrl) {
        return new DataPluginConfig(
                jdbcUrl, null, null, null,
                DataSourceFactory.DEFAULT_POOL_NAME,
                DataSourceFactory.DEFAULT_MAX_POOL_SIZE,
                List.of("classpath:db/migration"),
                MigrationRunner.DEFAULT_HISTORY_TABLE);
    }

    public static DataPluginConfig load(ConfigService config, String pluginId) {
        Objects.requireNonNull(config, "config");
        String namespace = pluginId == null || pluginId.isBlank() ? DataPlugin.PLUGIN_ID : pluginId;
        String jdbcUrl = lookup(config, namespace, "jdbc-url", "jdbcUrl", "jdbc.url");
        if (jdbcUrl == null) {
            throw new ApiException(ErrorCode.INTERNAL,
                    "data-plugin: 缺少必填配置 jdbc-url（plugins." + namespace + ".jdbc-url）");
        }
        String locationsRaw = lookup(config, namespace, "flyway-locations", "flywayLocations", "flyway.locations");
        List<String> locations = csv(locationsRaw == null ? "classpath:db/migration" : locationsRaw);
        return new DataPluginConfig(
                jdbcUrl,
                lookup(config, namespace, "jdbc-username", "jdbcUsername"),
                lookup(config, namespace, "jdbc-password", "jdbcPassword"),
                lookup(config, namespace, "jdbc-driver-class", "jdbcDriverClass"),
                lookupOrDefault(config, namespace, DataSourceFactory.DEFAULT_POOL_NAME,
                        "pool-name", "poolName"),
                poolSize(config, namespace),
                locations,
            lookupOrDefault(config, namespace, defaultHistoryTable(namespace),
                    "flyway-history-table", "flywayHistoryTable"));
    }

    static String defaultHistoryTable(String namespace) {
        return "flyway_schema_history_" + namespace.replaceAll("[^A-Za-z0-9]", "_");
    }

    private static int poolSize(ConfigService config, String namespace) {
        String raw = lookup(config, namespace, "pool-maximum-size", "poolMaximumSize");
        if (raw == null) {
            return DataSourceFactory.DEFAULT_MAX_POOL_SIZE;
        }
        try {
            int size = Integer.parseInt(raw.trim());
            if (size < 1) {
                throw new ApiException(ErrorCode.INTERNAL,
                        "data-plugin: 配置 pool-maximum-size 必须 >= 1，当前 " + raw);
            }
            return size;
        } catch (NumberFormatException failure) {
            throw new ApiException(ErrorCode.INTERNAL,
                    "data-plugin: 配置 pool-maximum-size 非法: " + raw, failure);
        }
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

    private static String lookupOrDefault(ConfigService config, String namespace, String fallback, String... keys) {
        String found = lookup(config, namespace, keys);
        return found == null ? fallback : found;
    }

    private static List<String> csv(String raw) {
        List<String> items = new ArrayList<>();
        for (String token : raw.split(",")) {
            if (!token.isBlank()) {
                items.add(token.trim());
            }
        }
        return List.copyOf(items);
    }
}

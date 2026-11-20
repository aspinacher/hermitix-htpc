package com.bb_docs.hermitix.data;

import com.bb_docs.hermitix.server.api.health.HealthCheck;
import com.bb_docs.hermitix.server.api.health.HealthResult;
import com.bb_docs.hermitix.server.api.health.State;
import com.zaxxer.hikari.HikariDataSource;
import com.zaxxer.hikari.HikariPoolMXBean;

import java.util.LinkedHashMap;
import java.util.Map;

/** data-plugin 健康探针：连接池运行态 + 连接数指标（CP-8 聚合）。 */
final class DataHealthCheck implements HealthCheck {

    private static final String NAME = "data";

    private final HikariDataSource dataSource;

    DataHealthCheck(HikariDataSource dataSource) {
        this.dataSource = dataSource;
    }

    @Override
    public String name() {
        return NAME;
    }

    @Override
    public HealthResult check() {
        try {
            if (!dataSource.isRunning()) {
                return HealthResult.down("hikari pool 未运行");
            }
            HikariPoolMXBean pool = dataSource.getHikariPoolMXBean();
            Map<String, Object> metrics = new LinkedHashMap<>();
            metrics.put("total", pool.getTotalConnections());
            metrics.put("active", pool.getActiveConnections());
            metrics.put("idle", pool.getIdleConnections());
            metrics.put("waiting", pool.getThreadsAwaitingConnection());
            metrics.put("maximum", dataSource.getMaximumPoolSize());
            return new HealthResult(State.UP, "hikari pool ok", metrics);
        } catch (RuntimeException failure) {
            return HealthResult.down("hikari 检查异常: " + failure.getMessage());
        }
    }
}

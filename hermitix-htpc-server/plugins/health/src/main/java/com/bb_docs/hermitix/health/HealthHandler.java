package com.bb_docs.hermitix.health;

import com.bb_docs.hermitix.server.api.health.State;
import com.bb_docs.hermitix.server.api.http.HttpExchange;
import com.bb_docs.hermitix.server.api.http.HttpHandler;

import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/**
 * GET /health（03 CP-8）：
 * status=liveness（进程 UP，handler 可执行即存活）+ readiness（各插件探针聚合）
 * + plugins（id/version/state 清单）+ checks（各探针明细）。
 * readiness=DOWN → 503（容器 healthcheck 指向 /health，非绿即不健康）；UP/DEGRADED → 200。
 */
public final class HealthHandler implements HttpHandler {

    private final HealthRegistry registry;
    private final PluginInventory inventory;
    private final MetricsRegistry metrics;

    public HealthHandler(HealthRegistry registry, PluginInventory inventory, MetricsRegistry metrics) {
        this.registry = registry;
        this.inventory = inventory;
        this.metrics = metrics;
    }

    @Override
    public void handle(HttpExchange exchange) {
        Map<String, HealthSnapshot> results = registry.runAll();
        List<State> states = results.values().stream().map(HealthSnapshot::state).toList();
        State readiness = HealthAggregator.overallOfStates(states);
        if (readiness != State.UP) {
            metrics.increment(Metrics.HEALTH_CHECK_FAILURES, Map.of("readiness", readiness.name()), 1);
        }

        Map<String, Object> body = new LinkedHashMap<>();
        body.put("status", readiness.name());
        body.put("liveness", State.UP.name());
        body.put("readiness", readiness.name());
        body.put("plugins", inventory.list().stream().map(PluginRecord::toMap).toList());
        Map<String, Object> checks = new LinkedHashMap<>();
        results.forEach((name, snapshot) -> checks.put(name, snapshot.toMap()));
        body.put("checks", checks);

        int status = readiness == State.DOWN ? 503 : 200;
        exchange.response().json(status, body);
    }
}

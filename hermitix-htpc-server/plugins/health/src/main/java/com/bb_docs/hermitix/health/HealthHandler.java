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

    /** ㊿+42轮：sec-baseline-audit #6——内部拓扑键（存储端点/公网端点）对公网隐身。
     * 默认过滤；环境变量/property hermitix.health.public-topology=true 可放开（运维诊断场景）。 */
    private static final java.util.Set<String> TOPOLOGY_KEYS = java.util.Set.of(
            "storageEndpoint", "storagePublicEndpoint", "publicEndpointConfigured", "storageDegraded");

    private static boolean publicTopology() {
        return Boolean.parseBoolean(System.getProperty("hermitix.health.public-topology",
                System.getenv().getOrDefault("HERMITIX_HEALTH_PUBLIC_TOPOLOGY", "false")));
    }

    private static Map<String, Object> sanitize(Map<String, Object> map) {
        if (publicTopology() || map == null) {
            return map;
        }
        Map<String, Object> out = new LinkedHashMap<>();
        map.forEach((k, v) -> {
            if (!TOPOLOGY_KEYS.contains(k)) {
                out.put(k, v);
            }
        });
        return out;
    }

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
        // ㊿+42轮：#6 拓扑键按开关过滤（默认过滤）——健康/连接池水位等诊断值保留。
        Map<String, Object> checks = new LinkedHashMap<>();
        results.forEach((name, snapshot) -> {
            Map<String, Object> view = snapshot.toMap();
            Object metrics = view.get("metrics");
            if (metrics instanceof Map<?, ?> map && !publicTopology()) {
                @SuppressWarnings("unchecked")
                Map<String, Object> typed = (Map<String, Object>) map;
                view.put("metrics", sanitize(typed));
            }
            checks.put(name, view);
        });
        body.put("checks", checks);

        int status = readiness == State.DOWN ? 503 : 200;
        exchange.response().json(status, body);
    }
}

package com.bb_docs.hermitix.server.host;

import com.bb_docs.hermitix.server.api.health.HealthCheck;

import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;

/** 宿主持有的健康探针登记处（health-plugin 聚合，见 01 §9）。 */
public final class HealthRegistry {

    private static final Map<String, HealthCheck> CHECKS = new ConcurrentHashMap<>();

    private HealthRegistry() {
    }

    public static void register(HealthCheck check) {
        CHECKS.put(check.name(), check);
    }

    public static void unregister(String name) {
        CHECKS.remove(name);
    }

    public static Map<String, HealthCheck> all() {
        return Map.copyOf(CHECKS);
    }
}

package com.bb_docs.hermitix.server.api.health;

/** HealthCheck 的一次检查结果。 */
public record HealthResult(State state, String detail, java.util.Map<String, Object> metrics) {

    public static HealthResult up(String detail) {
        return new HealthResult(State.UP, detail, java.util.Map.of());
    }

    public static HealthResult down(String detail) {
        return new HealthResult(State.DOWN, detail, java.util.Map.of());
    }

    public static HealthResult degraded(String detail) {
        return new HealthResult(State.DEGRADED, detail, java.util.Map.of());
    }
}

package com.bb_docs.hermitix.health;

import com.bb_docs.hermitix.server.api.health.HealthResult;
import com.bb_docs.hermitix.server.api.health.State;

import java.util.LinkedHashMap;
import java.util.Map;

/** 单个健康探针的一次运行快照（/health checks 段的最小单元）。 */
public record HealthSnapshot(String name, State state, String detail, Map<String, Object> metrics) {

    public static HealthSnapshot from(String name, HealthResult result) {
        return new HealthSnapshot(name, result.state(), result.detail(), result.metrics());
    }

    /** 探针抛异常时按 DOWN 收纳（单点失败不阻塞其余探针）。 */
    public static HealthSnapshot failed(String name, String detail) {
        return new HealthSnapshot(name, State.DOWN, detail, Map.of());
    }

    /** /health JSON 序列化视图（顺序稳定，便于控制台与测试断言）。 */
    public Map<String, Object> toMap() {
        Map<String, Object> m = new LinkedHashMap<>();
        m.put("state", state.name());
        m.put("detail", detail);
        if (metrics != null && !metrics.isEmpty()) {
            m.put("metrics", metrics);
        }
        return m;
    }
}

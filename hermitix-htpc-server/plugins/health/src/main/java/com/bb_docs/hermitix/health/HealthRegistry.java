package com.bb_docs.hermitix.health;

import com.bb_docs.hermitix.server.api.health.HealthCheck;
import com.bb_docs.hermitix.server.api.health.HealthResult;
import com.bb_docs.hermitix.server.api.health.State;

import java.util.ArrayList;
import java.util.Comparator;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;

/**
 * 健康探针收纳处：宿主把 PluginContext.registerHealth(HealthCheck) 委托到此处
 * （宿主经 {@link HealthService} SPI 取得本实例，接线在 P0-10 冒烟落地）。
 * 线程安全：探针可并发运行，反注册与运行互不阻塞。
 */
public final class HealthRegistry {

    private final Map<String, HealthCheck> checks = new ConcurrentHashMap<>();

    /** start 期收纳；同名覆盖（后注册者生效，便于插件重启换探针）。 */
    public HealthRegistry register(HealthCheck check) {
        if (check == null || check.name() == null || check.name().isBlank()) {
            throw new IllegalArgumentException("health check name 不能为空");
        }
        checks.put(check.name(), check);
        return this;
    }

    /** 反注册单个探针；不存在返回 false。 */
    public boolean unregister(String name) {
        return checks.remove(name) != null;
    }

    /** stop 语义：清空全部探针（与 start 成对，防卸载后悬挂探针）。 */
    public void clear() {
        checks.clear();
    }

    public int size() {
        return checks.size();
    }

    /** 探针名（自然序，输出稳定）。 */
    public List<String> names() {
        List<String> out = new ArrayList<>(checks.keySet());
        out.sort(Comparator.naturalOrder());
        return out;
    }

    /** 运行全部探针；探针抛异常按 DOWN 收纳且 detail 带异常摘要，单点失败不阻塞其余。 */
    public Map<String, HealthSnapshot> runAll() {
        Map<String, HealthSnapshot> out = new LinkedHashMap<>();
        for (String name : names()) {
            HealthCheck check = checks.get(name);
            if (check == null) {
                continue;
            }
            try {
                out.put(name, HealthSnapshot.from(name, check.check()));
            } catch (Exception e) {
                String detail = "probe failed: " + e.getClass().getSimpleName() + ": " + e.getMessage();
                out.put(name, HealthSnapshot.failed(name, detail));
            }
        }
        return out;
    }

    /** 便捷聚合（等价 HealthAggregator.overallOfStates(runAll() 的 state 集合)）。 */
    public State overall() {
        State overall = State.UP;
        for (HealthSnapshot s : runAll().values()) {
            if (s.state() == State.DOWN) {
                return State.DOWN;
            }
            if (s.state() == State.DEGRADED) {
                overall = State.DEGRADED;
            }
        }
        return overall;
    }
}

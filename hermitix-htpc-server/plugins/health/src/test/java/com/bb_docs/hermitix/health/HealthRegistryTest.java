package com.bb_docs.hermitix.health;

import com.bb_docs.hermitix.server.api.health.HealthCheck;
import com.bb_docs.hermitix.server.api.health.HealthResult;
import com.bb_docs.hermitix.server.api.health.State;

import org.junit.jupiter.api.Test;

import java.util.List;
import java.util.Map;

import static org.junit.jupiter.api.Assertions.*;

/** 收纳/反注册（stop 语义）/异常探针/边界。 */
class HealthRegistryTest {

    private final HealthRegistry registry = new HealthRegistry();

    private static HealthCheck checkOf(String name, State state) {
        return new HealthCheck() {
            @Override
            public String name() {
                return name;
            }

            @Override
            public HealthResult check() {
                return new HealthResult(state, name + " detail", Map.of());
            }
        };
    }

    @Test
    void registerCollectsAndRunAllReturnsEachSnapshot() {
        registry.register(checkOf("db", State.UP));
        registry.register(checkOf("cache", State.DEGRADED));
        assertEquals(2, registry.size());
        Map<String, HealthSnapshot> all = registry.runAll();
        assertEquals(List.of("cache", "db"), List.copyOf(all.keySet()));
        assertEquals(State.DEGRADED, all.get("cache").state());
        assertEquals("db detail", all.get("db").detail());
    }

    @Test
    void unregisterRemovesSingleCheck() {
        registry.register(checkOf("db", State.UP));
        registry.register(checkOf("cache", State.UP));
        assertTrue(registry.unregister("db"));
        assertFalse(registry.unregister("db"));
        assertEquals(1, registry.size());
        assertFalse(registry.runAll().containsKey("db"));
    }

    @Test
    void stopSemanticsClearRemovesAll() {
        registry.register(checkOf("db", State.UP));
        registry.register(checkOf("cache", State.DEGRADED));
        registry.clear();
        assertEquals(0, registry.size());
        assertTrue(registry.runAll().isEmpty());
        assertEquals(State.UP, registry.overall());
    }

    @Test
    void throwingProbeIsReportedDown() {
        registry.register(new HealthCheck() {
            @Override
            public String name() {
                return "boom";
            }

            @Override
            public HealthResult check() {
                throw new IllegalStateException("pool exhausted");
            }
        });
        HealthSnapshot s = registry.runAll().get("boom");
        assertEquals(State.DOWN, s.state());
        assertTrue(s.detail().contains("pool exhausted"));
    }

    @Test
    void reRegisterSameNameReplacesPreviousProbe() {
        registry.register(checkOf("db", State.UP));
        registry.register(checkOf("db", State.DOWN));
        assertEquals(1, registry.size());
        assertEquals(State.DOWN, registry.runAll().get("db").state());
    }

    @Test
    void blankNameRejected() {
        assertThrows(IllegalArgumentException.class, () -> registry.register(checkOf("  ", State.UP)));
        assertThrows(IllegalArgumentException.class, () -> registry.register(null));
    }
}

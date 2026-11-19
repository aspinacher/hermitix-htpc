package com.bb_docs.hermitix.health;

import com.bb_docs.hermitix.server.api.health.HealthResult;
import com.bb_docs.hermitix.server.api.health.State;

import org.junit.jupiter.api.Test;

import java.util.List;

import static org.junit.jupiter.api.Assertions.assertEquals;

/** 聚合语义：任一 DOWN → DOWN；无 DOWN 有 DEGRADED → DEGRADED；全 UP/空集 → UP。 */
class HealthAggregatorTest {

    @Test
    void singlePluginUpAggregatesUp() {
        assertEquals(State.UP, HealthAggregator.overall(List.of(HealthResult.up("ok"))));
    }

    @Test
    void singlePluginDownAggregatesDown() {
        assertEquals(State.DOWN, HealthAggregator.overall(List.of(HealthResult.down("db down"))));
    }

    @Test
    void singlePluginDegradedAggregatesDegraded() {
        assertEquals(State.DEGRADED, HealthAggregator.overall(List.of(HealthResult.degraded("slow"))));
    }

    @Test
    void downDominatesMixedSet() {
        assertEquals(State.DOWN, HealthAggregator.overall(List.of(
                HealthResult.up("a"),
                HealthResult.degraded("b"),
                HealthResult.down("c"))));
    }

    @Test
    void degradedWithoutDownAggregatesDegraded() {
        assertEquals(State.DEGRADED, HealthAggregator.overall(List.of(
                HealthResult.up("a"),
                HealthResult.degraded("b"))));
    }

    @Test
    void emptySetAggregatesUp() {
        assertEquals(State.UP, HealthAggregator.overall(List.of()));
        assertEquals(State.UP, HealthAggregator.overallOfStates(List.of()));
    }
}

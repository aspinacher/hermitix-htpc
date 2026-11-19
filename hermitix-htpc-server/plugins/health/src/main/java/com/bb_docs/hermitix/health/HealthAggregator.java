package com.bb_docs.hermitix.health;

import com.bb_docs.hermitix.server.api.health.HealthResult;
import com.bb_docs.hermitix.server.api.health.State;

import java.util.Collection;

/**
 * 健康聚合语义（03 CP-8 FP-C81）：
 * 任一 DOWN → 整体 DOWN；否则任一 DEGRADED → 整体 DEGRADED；全 UP 或空集 → UP。
 */
public final class HealthAggregator {

    private HealthAggregator() {
    }

    public static State overall(Collection<HealthResult> results) {
        State overall = State.UP;
        for (HealthResult r : results) {
            if (r == null) {
                continue;
            }
            if (r.state() == State.DOWN) {
                return State.DOWN;
            }
            if (r.state() == State.DEGRADED) {
                overall = State.DEGRADED;
            }
        }
        return overall;
    }

    public static State overallOfStates(Collection<State> states) {
        State overall = State.UP;
        for (State s : states) {
            if (s == State.DOWN) {
                return State.DOWN;
            }
            if (s == State.DEGRADED) {
                overall = State.DEGRADED;
            }
        }
        return overall;
    }
}

package com.bb_docs.hermitix.learn.service;

import com.bb_docs.hermitix.server.api.health.HealthCheck;
import com.bb_docs.hermitix.server.api.health.HealthResult;
import com.bb_docs.hermitix.server.api.health.State;
import com.bb_docs.hermitix.server.api.spi.DataAccess;
import com.bb_docs.hermitix.learn.mapper.CardMapper;

import java.time.LocalDateTime;
import java.util.LinkedHashMap;
import java.util.Map;

/** learn 健康探针（LE 验收）：数据源可达（到期队列查询可跑）。 */
public final class LearnHealthCheck implements HealthCheck {

    private final DataAccess data;

    public LearnHealthCheck(DataAccess data) {
        this.data = data;
    }

    @Override
    public String name() {
        return "learn";
    }

    @Override
    public HealthResult check() {
        try {
            data.mapper(CardMapper.class).dueQueue("local", LocalDateTime.now(), 1);
            Map<String, Object> metrics = new LinkedHashMap<>();
            metrics.put("datasource", "ok");
            return new HealthResult(State.UP, "learn ok", metrics);
        } catch (Throwable failure) {
            Throwable root = failure.getCause() != null ? failure.getCause() : failure;
            return HealthResult.down("learn 数据源不可用: " + root.getClass().getName() + ": " + root.getMessage());
        }
    }
}

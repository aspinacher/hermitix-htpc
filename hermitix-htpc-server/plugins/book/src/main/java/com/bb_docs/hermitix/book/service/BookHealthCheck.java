package com.bb_docs.hermitix.book.service;

import com.bb_docs.hermitix.server.api.health.HealthCheck;
import com.bb_docs.hermitix.server.api.health.HealthResult;
import com.bb_docs.hermitix.server.api.health.State;
import com.bb_docs.hermitix.server.api.spi.DataAccess;
import com.bb_docs.hermitix.book.mapper.BookMapper;

import java.util.LinkedHashMap;
import java.util.Map;

/** book 健康探针（BK 验收）：藏书计数 + 存储端点 + 降级位。 */
public final class BookHealthCheck implements HealthCheck {

    private final DataAccess data;
    private final BookConfig cfg;
    private final BookStorage storage;

    public BookHealthCheck(DataAccess data, BookConfig cfg, BookStorage storage) {
        this.data = data;
        this.cfg = cfg;
        this.storage = storage;
    }

    @Override
    public String name() {
        return "book";
    }

    @Override
    public HealthResult check() {
        try {
            long books = data.mapper(BookMapper.class).count();
            Map<String, Object> metrics = new LinkedHashMap<>();
            metrics.put("books", books);
            metrics.put("storageEndpoint", cfg.s3Endpoint());
            metrics.put("storageDegraded", storage.isDegraded());
            return new HealthResult(State.UP, "book ok", metrics);
        } catch (Throwable failure) {
            Throwable root = failure.getCause() != null ? failure.getCause() : failure;
            return HealthResult.down("book 数据源不可用: " + root.getClass().getName() + ": " + root.getMessage());
        }
    }
}

package com.bb_docs.hermitix.docs.service;

import com.bb_docs.hermitix.server.api.health.HealthCheck;
import com.bb_docs.hermitix.server.api.health.HealthResult;
import com.bb_docs.hermitix.server.api.health.State;
import com.bb_docs.hermitix.server.api.spi.DataAccess;
import com.bb_docs.hermitix.docs.mapper.DocMapper;

import java.util.LinkedHashMap;
import java.util.Map;

/** docs 健康探针（DC 验收）：文档计数 + 存储端点 + 降级位。 */
public final class DocsHealthCheck implements HealthCheck {

    private final DataAccess data;
    private final DocsConfig cfg;
    private final DocsStorage storage;

    public DocsHealthCheck(DataAccess data, DocsConfig cfg, DocsStorage storage) {
        this.data = data;
        this.cfg = cfg;
        this.storage = storage;
    }

    @Override
    public String name() {
        return "docs";
    }

    @Override
    public HealthResult check() {
        try {
            long docs = data.mapper(DocMapper.class).count();
            Map<String, Object> metrics = new LinkedHashMap<>();
            metrics.put("documents", docs);
            metrics.put("storageEndpoint", cfg.s3Endpoint());
            metrics.put("storageDegraded", storage.isDegraded());
            return new HealthResult(State.UP, "docs ok", metrics);
        } catch (Throwable failure) {
            Throwable root = failure.getCause() != null ? failure.getCause() : failure;
            return HealthResult.down("docs 数据源不可用: " + root.getClass().getName() + ": " + root.getMessage());
        }
    }
}

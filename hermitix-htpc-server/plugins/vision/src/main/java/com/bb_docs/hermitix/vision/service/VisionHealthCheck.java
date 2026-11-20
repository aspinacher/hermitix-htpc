package com.bb_docs.hermitix.vision.service;

import com.bb_docs.hermitix.server.api.health.HealthCheck;
import com.bb_docs.hermitix.server.api.health.HealthResult;
import com.bb_docs.hermitix.server.api.health.State;
import com.bb_docs.hermitix.server.api.spi.DataAccess;
import com.bb_docs.hermitix.vision.mapper.PhotoMapper;

import java.util.LinkedHashMap;
import java.util.Map;

/** vision 健康探针（VI 验收）：照片计数 + 存储端点 + 降级位。 */
public final class VisionHealthCheck implements HealthCheck {

    private final DataAccess data;
    private final VisionConfig cfg;
    private final VisionStorage storage;

    public VisionHealthCheck(DataAccess data, VisionConfig cfg, VisionStorage storage) {
        this.data = data;
        this.cfg = cfg;
        this.storage = storage;
    }

    @Override
    public String name() {
        return "vision";
    }

    @Override
    public HealthResult check() {
        try {
            long photos = data.mapper(PhotoMapper.class).count();
            Map<String, Object> metrics = new LinkedHashMap<>();
            metrics.put("photos", photos);
            metrics.put("storageEndpoint", cfg.s3Endpoint());
            metrics.put("storageDegraded", storage.isDegraded());
            return new HealthResult(State.UP, "vision ok", metrics);
        } catch (Throwable failure) {
            Throwable root = failure.getCause() != null ? failure.getCause() : failure;
            return HealthResult.down("vision 数据源不可用: " + root.getClass().getName() + ": " + root.getMessage());
        }
    }
}

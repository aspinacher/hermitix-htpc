package com.bb_docs.hermitix.media.service;

import com.bb_docs.hermitix.media.mapper.MediaItemMapper;
import com.bb_docs.hermitix.media.mapper.TranscodeMapper;
import com.bb_docs.hermitix.server.api.health.HealthCheck;
import com.bb_docs.hermitix.server.api.health.HealthResult;
import com.bb_docs.hermitix.server.api.health.State;
import com.bb_docs.hermitix.server.api.spi.DataAccess;

import java.util.LinkedHashMap;
import java.util.Map;

/**
 * media 健康探针（health-plugin 聚合，宿主 /health 暴露）：
 * 库可达（media_item 计数）+ 转码队列深度 + 对象存储端点配置（M-6 预签名可达性诊断位）。
 */
public final class MediaHealthCheck implements HealthCheck {

    private final DataAccess data;
    private final MediaPluginConfig cfg;

    public MediaHealthCheck(DataAccess data, MediaPluginConfig cfg) {
        this.data = data;
        this.cfg = cfg;
    }

    @Override
    public String name() {
        return "media";
    }

    @Override
    public HealthResult check() {
        try (var ignored = data.dataSource().getConnection()) {
            // mapper 计数返回 primitive long（接口签名如此），无需判空
            long items = data.mapper(MediaItemMapper.class).count();
            long activeJobs = data.mapper(TranscodeMapper.class).countActive();
            Map<String, Object> metrics = new LinkedHashMap<>();
            metrics.put("mediaItems", items);
            metrics.put("activeTranscodeJobs", activeJobs);
            metrics.put("storageEndpoint", cfg.s3Endpoint());
            metrics.put("storagePublicEndpoint", cfg.s3PublicEndpoint());
            metrics.put("publicEndpointConfigured", cfg.s3PublicEndpointConfigured());
            return new HealthResult(State.UP, "media ok", metrics);
        } catch (Throwable failure) {
            // 代理层 InvocationTargetException 包裹真实异常在 getCause()，且 getMessage() 可能为 null
            Throwable root = failure.getCause() != null ? failure.getCause() : failure;
            return HealthResult.down("media 数据源不可用: " + root.getClass().getName() + ": " + root.getMessage());
        }
    }
}

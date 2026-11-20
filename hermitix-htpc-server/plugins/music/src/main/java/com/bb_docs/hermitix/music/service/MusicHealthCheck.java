package com.bb_docs.hermitix.music.service;

import com.bb_docs.hermitix.music.mapper.TrackMapper;
import com.bb_docs.hermitix.server.api.health.HealthCheck;
import com.bb_docs.hermitix.server.api.health.HealthResult;
import com.bb_docs.hermitix.server.api.health.State;
import com.bb_docs.hermitix.server.api.spi.DataAccess;

import java.util.LinkedHashMap;
import java.util.Map;

/** music 健康探针（MU-6）：曲目计数 + 存储端点 + 降级位。 */
public final class MusicHealthCheck implements HealthCheck {

    private final DataAccess data;
    private final MusicConfig cfg;
    private final MusicStorage storage;

    public MusicHealthCheck(DataAccess data, MusicConfig cfg, MusicStorage storage) {
        this.data = data;
        this.cfg = cfg;
        this.storage = storage;
    }

    @Override
    public String name() {
        return "music";
    }

    @Override
    public HealthResult check() {
        try {
            long tracks = data.mapper(TrackMapper.class).count();
            Map<String, Object> metrics = new LinkedHashMap<>();
            metrics.put("tracks", tracks);
            metrics.put("storageEndpoint", cfg.s3Endpoint());
            metrics.put("storageDegraded", storage.isDegraded());
            return new HealthResult(State.UP, "music ok", metrics);
        } catch (Throwable failure) {
            Throwable root = failure.getCause() != null ? failure.getCause() : failure;
            return HealthResult.down("music 数据源不可用: " + root.getClass().getName() + ": " + root.getMessage());
        }
    }
}

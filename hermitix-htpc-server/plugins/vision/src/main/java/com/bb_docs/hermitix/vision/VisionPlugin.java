package com.bb_docs.hermitix.vision;

import com.bb_docs.hermitix.server.api.plugin.Plugin;
import com.bb_docs.hermitix.server.api.plugin.PluginContext;
import com.bb_docs.hermitix.server.api.spi.AuthService;
import com.bb_docs.hermitix.server.api.spi.DataAccess;
import com.bb_docs.hermitix.vision.mapper.VisionMappers;
import com.bb_docs.hermitix.vision.service.VisionConfig;
import com.bb_docs.hermitix.vision.service.VisionConvertService;
import com.bb_docs.hermitix.vision.service.VisionHealthCheck;
import com.bb_docs.hermitix.vision.service.VisionUploadService;
import com.bb_docs.hermitix.vision.service.VisionScanService;
import com.bb_docs.hermitix.vision.service.VisionStorage;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

import java.util.List;

/**
 * M2 vision-plugin 入口（docs/05 主功能扩展方案）。
 * 启动序列：配置 → 共享数据层 → mapper 全量断言 → Flyway V1（独立 history 表）→
 * 存储（不可用降级不阻断）→ 路由装配（受保护挂 VisionGuard）→ 健康登记。
 */
public final class VisionPlugin implements Plugin {

    private static final Logger LOG = LoggerFactory.getLogger(VisionPlugin.class);
    private static final String MIGRATION_HISTORY = "flyway_schema_history_vision_plugin";

    private VisionStorage storage;

    @Override
    public void start(PluginContext ctx) {
        VisionConfig cfg = VisionConfig.load(ctx.config(), ctx.pluginId());
        DataAccess data = ctx.service(DataAccess.class);

        data.registerMappers(VisionMappers.all());
        data.assertMappersRegistered(VisionMappers.all());
        data.migrate(List.of("classpath:db/migration"), MIGRATION_HISTORY);

        VisionStorage created;
        try {
            created = new VisionStorage(cfg);
        } catch (RuntimeException failure) {
            LOG.warn("vision-plugin: 对象存储不可用，以降级模式继续（{}）", String.valueOf(failure.getMessage()));
            created = VisionStorage.degraded(cfg);
        }
        this.storage = created;

        VisionScanService scan = new VisionScanService(cfg, data, storage);
        VisionConvertService convert = new VisionConvertService(data, storage);
        VisionUploadService upload = new VisionUploadService(data, storage::put, cfg.uploadMaxBytes());
        AuthService auth = ctx.service(AuthService.class);
        com.bb_docs.hermitix.server.api.event.EventBus events = ctx.service(com.bb_docs.hermitix.server.api.event.EventBus.class);
        com.bb_docs.hermitix.server.api.spi.StorageProfiles storageProfiles = null;
        try {
            storageProfiles = ctx.service(com.bb_docs.hermitix.server.api.spi.StorageProfiles.class);
        } catch (IllegalStateException notYet) {
            // storage-plugin 可能后加载：拿不到不阻断启动
        }
        VisionEndpoints.Ctx mctx = new VisionEndpoints.Ctx(data, cfg, storage, scan, convert, upload, auth, events, storageProfiles);
        VisionEndpoints.register(ctx.router(), mctx);

        ctx.registerHealth(new VisionHealthCheck(data, cfg, storage));
        LOG.info("vision-plugin started (id={}, routes registered)", ctx.pluginId());
    }

    @Override
    public void stop() {
        if (storage != null) {
            storage.close();
            storage = null;
        }
        LOG.info("vision-plugin stopped, storage closed");
    }
}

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
    /** VIS-35：到期自动清理调度（守护线程；平台无调度设施——间隔 ≤0 配置禁用，GET /trash 惰性清理兜底）。 */
    private java.util.concurrent.ScheduledExecutorService purgeScheduler;

    @Override
    public void start(PluginContext ctx) {
        VisionConfig cfg = VisionConfig.load(ctx.config(), ctx.pluginId());
        DataAccess data = ctx.service(DataAccess.class);

        data.registerMappers(VisionMappers.all());
        data.assertMappersRegistered(VisionMappers.all());
        data.migrate(List.of("classpath:db/migration"), MIGRATION_HISTORY);

        // 第294轮：SPI 先于存储构造解析（绑定路由用；storage-plugin 可能后加载——拿不到不阻断启动，
        // 绑定的相册 I/O 将显式报错而非静默回落全局）
        com.bb_docs.hermitix.server.api.spi.StorageProfiles storageProfiles = null;
        try {
            storageProfiles = ctx.service(com.bb_docs.hermitix.server.api.spi.StorageProfiles.class);
        } catch (IllegalStateException notYet) {
            // storage-plugin 可能后加载：拿不到不阻断启动
        }

        VisionStorage created;
        try {
            created = new VisionStorage(cfg, storageProfiles);
        } catch (RuntimeException failure) {
            LOG.warn("vision-plugin: 对象存储不可用，以降级模式继续（{}）", String.valueOf(failure.getMessage()));
            created = VisionStorage.degraded(cfg, storageProfiles);
        }
        this.storage = created;

        VisionScanService scan = new VisionScanService(cfg, data, storage);
        VisionConvertService convert = new VisionConvertService(data, storage);
        VisionUploadService upload = new VisionUploadService(data, storage::put, cfg.uploadMaxBytes());
        AuthService auth = ctx.service(AuthService.class);
        com.bb_docs.hermitix.server.api.event.EventBus events = ctx.service(com.bb_docs.hermitix.server.api.event.EventBus.class);
        VisionEndpoints.Ctx mctx = new VisionEndpoints.Ctx(data, cfg, storage, scan, convert, upload, auth, events, storageProfiles);
        VisionEndpoints.register(ctx.router(), mctx);

        ctx.registerHealth(new VisionHealthCheck(data, cfg, storage));
        startTrashPurge(cfg, data, storage, events);
        LOG.info("vision-plugin started (id={}, routes registered)", ctx.pluginId());
    }

    /** VIS-35：到期自动清理——启动 5 分钟后首跑，随后按配置间隔（默认 24h）固定延迟循环；异常只记日志不杀线程。 */
    private void startTrashPurge(VisionConfig cfg, DataAccess data, VisionStorage storage,
                                 com.bb_docs.hermitix.server.api.event.EventBus events) {
        int intervalHours = cfg.trashPurgeIntervalHours();
        if (intervalHours <= 0) {
            LOG.info("vision trash purge scheduled task disabled (trash.purge-interval-hours={})", intervalHours);
            return;
        }
        com.bb_docs.hermitix.vision.service.VisionTrashService trash =
                com.bb_docs.hermitix.vision.service.VisionTrashService.of(data, storage, events);
        this.purgeScheduler = java.util.concurrent.Executors.newSingleThreadScheduledExecutor(r -> {
            Thread t = new Thread(r, "vision-trash-purge");
            t.setDaemon(true);
            return t;
        });
        this.purgeScheduler.scheduleWithFixedDelay(() -> {
            try {
                // COM-05 B3（G5 主路径）：先对「未来 24h 到期」项发 T-1 预警，再清理已到期项
                // （预警失败不阻断清理——通知缺失可容忍，清理误删不可容忍）
                try {
                    int warned = trash.emitPurgeSoonWarnings();
                    if (warned > 0) {
                        LOG.info("vision trash: T-1 清理预警发出 {} 条", warned);
                    }
                } catch (RuntimeException warningFailure) {
                    LOG.warn("vision trash: T-1 预警失败（{}）", String.valueOf(warningFailure.getMessage()));
                }
                java.util.Map<String, Object> result = trash.purgeExpired();
                Object purged = result.get("purgedCount");
                if (purged instanceof Integer count && count > 0) {
                    LOG.info("vision trash: 到期清理 {} 张", count);
                }
            } catch (RuntimeException failure) {
                LOG.warn("vision trash: 到期清理任务异常（{}）", String.valueOf(failure.getMessage()));
            }
        }, 300L, java.util.concurrent.TimeUnit.HOURS.toSeconds(intervalHours),
                java.util.concurrent.TimeUnit.SECONDS);
    }

    @Override
    public void stop() {
        if (purgeScheduler != null) {
            purgeScheduler.shutdownNow();
            purgeScheduler = null;
        }
        if (storage != null) {
            storage.close();
            storage = null;
        }
        LOG.info("vision-plugin stopped, storage closed");
    }
}

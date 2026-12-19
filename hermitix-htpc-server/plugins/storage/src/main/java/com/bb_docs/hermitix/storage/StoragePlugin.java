package com.bb_docs.hermitix.storage;

import com.bb_docs.hermitix.server.api.health.HealthCheck;
import com.bb_docs.hermitix.server.api.health.HealthResult;
import com.bb_docs.hermitix.server.api.health.State;
import com.bb_docs.hermitix.server.api.plugin.Plugin;
import com.bb_docs.hermitix.server.api.plugin.PluginContext;
import com.bb_docs.hermitix.server.api.spi.DataAccess;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/**
 * storage-plugin 入口（第232轮）：平台级对象存储配置管理。
 * <ul>
 *   <li>V1 迁移 storage_profile + mapper 注册（data-plugin 之后加载，依赖 Plugin-Dependencies 保证）；</li>
 *   <li>管理 API /api/storage/profiles（admin-only，密钥只写不回显）；</li>
 *   <li>对外取回服务：宿主/其他插件经 {@link #profiles()} 使用（与 config-plugin registry 同范式）；</li>
 *   <li>健康检查：报告配置数（不含密钥）。</li>
 * </ul>
 */
import com.bb_docs.hermitix.storage.fm.FmEndpoints;
import com.bb_docs.hermitix.storage.fm.FmRefEndpoints;
import com.bb_docs.hermitix.storage.fm.FsBrowseService;
import com.bb_docs.hermitix.storage.fm.FsEndpoints;
import com.bb_docs.hermitix.storage.fm.FmRefService;
import com.bb_docs.hermitix.storage.fm.FmService;
import com.bb_docs.hermitix.storage.fm.FmStore;
import com.bb_docs.hermitix.storage.fm.FmTransferEndpoints;
import com.bb_docs.hermitix.storage.fm.FmTransferService;
import com.bb_docs.hermitix.storage.fm.FmUsageService;
import com.bb_docs.hermitix.storage.fm.mapper.FmRecycleMapper;
import com.bb_docs.hermitix.storage.fm.mapper.FmRefMapper;
import com.bb_docs.hermitix.storage.mapper.StorageProfileMapper;

public final class StoragePlugin implements Plugin {

    private static final Logger log = LoggerFactory.getLogger(StoragePlugin.class);

    private StorageProfiles profiles;
    private PluginContext hostCtx;
    /** FM P1 批：文件管理域服务与到期清理调度（守护线程；stop 时关闭）。 */
    private FmService fmService;
    private java.util.concurrent.ScheduledExecutorService fmPurgeScheduler;

    @Override
    public void start(PluginContext ctx) {
        this.hostCtx = ctx;
        DataAccess data = ctx.service(DataAccess.class);
        if (data == null) {
            throw new IllegalStateException("data-plugin 未就绪（Plugin-Dependencies 应为 data-plugin）");
        }
        data.registerMappers(List.of(StorageProfileMapper.class, FmRecycleMapper.class, FmRefMapper.class));
        data.assertMappersRegistered(List.of(StorageProfileMapper.class, FmRecycleMapper.class, FmRefMapper.class));
        data.migrate(List.of("classpath:db/migration"), "flyway_schema_history_storage");
        profiles = new StorageProfiles(data, ctx);
        StorageEndpoints.register(ctx.router(), ctx, profiles);
        // COM-03 (IA §9.6 域绑定分区)：各域当前生效配置反查端点（admin-only，追加式；profiles 管理 API 不变）。
        StorageBindingEndpoints.register(ctx.router(), ctx, profiles);
        // 第292轮：LOCAL 后端对象读取端点（admin guard 同款口径；追加式，既有路由不变）。
        LocalObjectEndpoints.register(ctx.router(), ctx, profiles);
        // FM P1 批：文件管理域 /api/file/**（admin-only）；S3 操作缝按 profile 缓存客户端构建。
        fmService = new FmService(profiles, data, profileId -> FmStore.of(profiles.client(profileId)));
        FmUsageService fmUsage = new FmUsageService(fmService);
        FmEndpoints.register(ctx.router(), ctx, fmService, fmUsage);
        // 文件管理域（A 版：浏览+下载）：/api/fs/**（admin-only 只读）；浏览根=fs.root 配置（缺省 <应用基址>/files），
        // 路径三层防护（词法/normalize 包含/real 包含）见 FsBrowseService；追加式，既有路由不变。
        FsEndpoints.register(ctx.router(), ctx, new FsBrowseService(ctx));
        // Storage-domain batch (FM-07/19): presign unified-management transfer credentials (via the
        // storage S3 SPI) + cross-domain reference registry (file_ref, V3 migration). Additive only;
        // fm-console batch routes/files untouched.
        FmRefService fmRefs = new FmRefService(data, profiles);
        // FM-19 integration closure (storage-p1 handoff): delete protection + rename/move ref sync
        // + meta ref list. Additive hook on fmService; existing fm-console routes untouched.
        fmService.attachRefService(fmRefs);
        // COM-05 B3：FM 回收站事件总线（宿主单例总线，ctx.events() 惰性解析——无启动顺序依赖）
        fmService.attachEventBus(ctx.events());
        FmTransferService fmTransfer = new FmTransferService(profiles, ctx);
        FmRefEndpoints.register(ctx.router(), ctx, fmRefs);
        FmTransferEndpoints.register(ctx.router(), ctx, fmTransfer);
        startFmPurge(ctx);
        // 第233轮：注册只读 SPI 供各业务插件经 ctx.service(StorageProfiles.class) 消费
        ctx.registerService(com.bb_docs.hermitix.server.api.spi.StorageProfiles.class,
                new StorageProfilesService(profiles));
        ctx.registerHealth(new HealthCheck() {
            @Override
            public String name() {
                return "storage";
            }

            @Override
            public HealthResult check() {
                Map<String, Object> metrics = new LinkedHashMap<>();
                metrics.put("profiles", profiles.list().size());
                return new HealthResult(State.UP, "storage ok", metrics);
            }
        });
        log.info("storage-plugin started (pluginId={}, profiles={})", ctx.pluginId(), profiles.list().size());
    }

    /** FM-14：回收站到期清理——启动 5 分钟后首跑，随后按间隔（fm.purge-interval-hours，默认 24h）固定延迟循环；
     * <=0 禁用；异常只记日志不杀线程（vision VIS-35 同款调度形态）。 */
    private void startFmPurge(PluginContext ctx) {
        int intervalHours = 24;
        try {
            String configured = ctx.config().get(ctx.pluginId(), "fm.purge-interval-hours", "24");
            intervalHours = Integer.parseInt(configured.trim());
        } catch (Exception ignored) {
            // 配置缺失或非法保持默认 24h
        }
        if (intervalHours <= 0) {
            log.info("fm trash purge scheduled task disabled (fm.purge-interval-hours={})", intervalHours);
            return;
        }
        this.fmPurgeScheduler = java.util.concurrent.Executors.newSingleThreadScheduledExecutor(r -> {
            Thread t = new Thread(r, "fm-trash-purge");
            t.setDaemon(true);
            return t;
        });
        this.fmPurgeScheduler.scheduleWithFixedDelay(() -> {
            try {
                java.util.Map<String, Object> result = fmService.purgeExpired();
                Object purged = result.get("purgedCount");
                if (purged instanceof Integer count && count > 0) {
                    log.info("fm trash: 到期清理 {} 条", count);
                }
            } catch (RuntimeException failure) {
                log.warn("fm trash purge failed: {}", String.valueOf(failure.getMessage()));
            }
        }, 5, Math.max(1, intervalHours) * 60L, java.util.concurrent.TimeUnit.MINUTES);
    }

    @Override
    public void stop() {
        if (fmPurgeScheduler != null) {
            fmPurgeScheduler.shutdownNow();
        }
        log.info("storage-plugin stopped");
    }

    /** 宿主接线入口：取回存储配置服务（新插件经 PluginContext.service 拿不到本插件自有服务时的替代）。 */
    public StorageProfiles profiles() {
        return profiles;
    }
}

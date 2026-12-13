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
import com.bb_docs.hermitix.storage.mapper.StorageProfileMapper;

public final class StoragePlugin implements Plugin {

    private static final Logger log = LoggerFactory.getLogger(StoragePlugin.class);

    private StorageProfiles profiles;
    private PluginContext hostCtx;

    @Override
    public void start(PluginContext ctx) {
        this.hostCtx = ctx;
        DataAccess data = ctx.service(DataAccess.class);
        if (data == null) {
            throw new IllegalStateException("data-plugin 未就绪（Plugin-Dependencies 应为 data-plugin）");
        }
        data.registerMappers(List.of(StorageProfileMapper.class));
        data.assertMappersRegistered(List.of(StorageProfileMapper.class));
        data.migrate(List.of("classpath:db/migration"), "flyway_schema_history_storage");
        profiles = new StorageProfiles(data, ctx);
        StorageEndpoints.register(ctx.router(), ctx, profiles);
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

    @Override
    public void stop() {
        log.info("storage-plugin stopped");
    }

    /** 宿主接线入口：取回存储配置服务（新插件经 PluginContext.service 拿不到本插件自有服务时的替代）。 */
    public StorageProfiles profiles() {
        return profiles;
    }
}

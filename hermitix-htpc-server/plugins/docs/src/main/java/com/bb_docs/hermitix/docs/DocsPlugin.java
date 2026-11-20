package com.bb_docs.hermitix.docs;

import com.bb_docs.hermitix.docs.mapper.DocsMappers;
import com.bb_docs.hermitix.docs.service.DocsConfig;
import com.bb_docs.hermitix.docs.service.DocsHealthCheck;
import com.bb_docs.hermitix.docs.service.DocsStorage;
import com.bb_docs.hermitix.server.api.plugin.Plugin;
import com.bb_docs.hermitix.server.api.plugin.PluginContext;
import com.bb_docs.hermitix.server.api.spi.AuthService;
import com.bb_docs.hermitix.server.api.spi.DataAccess;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

import java.util.List;

/**
 * M5 docs-plugin 入口（docs/05 主功能扩展方案，五域最后一域）。
 * 启动序列：配置 → 共享数据层 → mapper 全量断言 → Flyway V1（独立 history 表）→
 * 存储（不可用降级不阻断）→ 路由装配（受保护挂 DocsGuard）→ 健康登记。
 */
public final class DocsPlugin implements Plugin {

    private static final Logger LOG = LoggerFactory.getLogger(DocsPlugin.class);
    private static final String MIGRATION_HISTORY = "flyway_schema_history_docs_plugin";

    private DocsStorage storage;

    @Override
    public void start(PluginContext ctx) {
        DocsConfig cfg = DocsConfig.load(ctx.config(), ctx.pluginId());
        DataAccess data = ctx.service(DataAccess.class);

        data.registerMappers(DocsMappers.all());
        data.assertMappersRegistered(DocsMappers.all());
        data.migrate(List.of("classpath:db/migration"), MIGRATION_HISTORY);

        DocsStorage created;
        try {
            created = new DocsStorage(cfg);
        } catch (RuntimeException failure) {
            LOG.warn("docs-plugin: 对象存储不可用，以降级模式继续（{}）", String.valueOf(failure.getMessage()));
            created = DocsStorage.degraded(cfg);
        }
        this.storage = created;

        AuthService auth = ctx.service(AuthService.class);
        DocsEndpoints.Ctx mctx = new DocsEndpoints.Ctx(data, cfg, storage, auth);
        DocsEndpoints.register(ctx.router(), mctx);

        ctx.registerHealth(new DocsHealthCheck(data, cfg, storage));
        LOG.info("docs-plugin started (id={}, routes registered)", ctx.pluginId());
    }

    @Override
    public void stop() {
        if (storage != null) {
            storage.close();
            storage = null;
        }
        LOG.info("docs-plugin stopped, storage closed");
    }
}

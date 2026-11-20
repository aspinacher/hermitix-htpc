package com.bb_docs.hermitix.<域>;

import com.bb_docs.hermitix.server.api.plugin.Plugin;
import com.bb_docs.hermitix.server.api.plugin.PluginContext;
import com.bb_docs.hermitix.server.api.spi.DataAccess;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

import java.util.List;

/**
 * <域>plugin 入口（从 docs/scaffold-plugin-template 复制）。
 * 启动序列：配置 → 共享数据层 → mapper 全量断言 → Flyway V1（独立 history 表）→
 * 路由装配（受保护挂 Guard）→ 健康登记。
 */
public final class XxPlugin implements Plugin {

    private static final Logger LOG = LoggerFactory.getLogger(XxPlugin.class);
    private static final String MIGRATION_HISTORY = "flyway_schema_history_<域>plugin";

    @Override
    public void start(PluginContext ctx) {
        DataAccess data = ctx.service(DataAccess.class);

        // data.registerMappers(XxMappers.all());
        // data.assertMappersRegistered(XxMappers.all());
        data.migrate(List.of("classpath:db/migration"), MIGRATION_HISTORY);

        // AuthService auth = ctx.service(AuthService.class);
        // XxEndpoints.register(ctx.router(), ...);
        // ctx.registerHealth(new XxHealthCheck(data));

        LOG.info("<域>plugin started (id={}, routes registered)", ctx.pluginId());
    }

    @Override
    public void stop() {
        LOG.info("<域>plugin stopped");
    }
}

package com.bb_docs.hermitix.taxonomy;

import com.bb_docs.hermitix.server.api.plugin.Plugin;
import com.bb_docs.hermitix.server.api.plugin.PluginContext;
import com.bb_docs.hermitix.server.api.spi.AuthService;
import com.bb_docs.hermitix.server.api.spi.DataAccess;
import com.bb_docs.hermitix.taxonomy.mapper.TaxMappers;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

import java.util.List;

/**
 * taxonomy-plugin 入口（可配置分类体系设计 2026-12-13）：
 * 共享数据层 → mapper 断言 → Flyway V1（独立 history 表）→ 路由装配（guard）。
 * 零存储依赖；维度按 (domain, user) 隔离。
 */
public final class TaxPlugin implements Plugin {

    private static final Logger LOG = LoggerFactory.getLogger(TaxPlugin.class);
    private static final String MIGRATION_HISTORY = "flyway_schema_history_taxonomy_plugin";

    @Override
    public void start(PluginContext ctx) {
        DataAccess data = ctx.service(DataAccess.class);
        data.registerMappers(TaxMappers.all());
        data.assertMappersRegistered(TaxMappers.all());
        data.migrate(List.of("classpath:db/migration"), MIGRATION_HISTORY);

        AuthService auth = ctx.service(AuthService.class);
        TaxEndpoints.register(ctx.router(), new TaxEndpoints.Ctx(data, auth));
        LOG.info("taxonomy-plugin started (id={}, routes registered)", ctx.pluginId());
    }

    @Override
    public void stop() {
        LOG.info("taxonomy-plugin stopped");
    }
}

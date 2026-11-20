package com.bb_docs.hermitix.data;

import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import com.bb_docs.hermitix.server.api.plugin.Plugin;
import com.bb_docs.hermitix.server.api.plugin.PluginContext;
import com.bb_docs.hermitix.server.api.spi.DataAccess;
import com.zaxxer.hikari.HikariDataSource;

import java.util.List;

/**
 * CP-3 data-plugin 入口（P0-06 主体，docs/03 CP-3 + docs/01 §7）。
 * start：按插件命名空间配置初始化 HikariCP + SqlSessionFactory + Flyway，
 * 断言声明 mapper 全部注册（media M-2 教训），失败快速失败 ApiException INTERNAL。
 */
public final class DataPlugin implements Plugin {

    public static final String PLUGIN_ID = "data-plugin";

    /** 本插件自有 mapper（业务插件的 mapper 经 DataAccess.registerMappers 自行注册）。 */
    private static final List<Class<?>> OWN_MAPPERS = List.of();

    private DataAccess data;

    /** start 缓存宿主持有上下文，供 stop 反注册（api stop() 无参）。 */
    private volatile PluginContext hostCtx;

    @Override
    public void start(PluginContext ctx) {
        try {
            this.hostCtx = ctx;
            DataPluginConfig settings = DataPluginConfig.load(ctx.config(), ctx.pluginId());
            this.data = com.bb_docs.hermitix.data.DataAccess.start(settings);
            data.registerMappers(OWN_MAPPERS);
            data.assertMappersRegistered(OWN_MAPPERS);
            data.migrate(settings.flywayLocations(), settings.flywayHistoryTable());
            ctx.registerHealth(new DataHealthCheck((HikariDataSource) data.dataSource()));
            ctx.registerService(DataAccess.class, data);
        } catch (ApiException failure) {
            this.data = null;
            throw failure;
        } catch (RuntimeException failure) {
            this.data = null;
            throw new ApiException(ErrorCode.INTERNAL, "data-plugin 启动失败: " + failure.getMessage(), failure);
        }
    }

    @Override
    public void stop() {
        if (hostCtx != null) {
            hostCtx.unregisterService(DataAccess.class);
        }
        DataAccess current = this.data;
        this.data = null;
        if (current != null) {
            current.close();
        }
    }

    public DataAccess data() {
        return data;
    }
}

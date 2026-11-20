package com.bb_docs.hermitix.auth;

import com.bb_docs.hermitix.server.api.event.EventBus;
import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import com.bb_docs.hermitix.server.api.plugin.Plugin;
import com.bb_docs.hermitix.server.api.plugin.PluginContext;
import com.bb_docs.hermitix.server.api.spi.AuthService;
import com.bb_docs.hermitix.server.api.spi.CacheService;
import com.bb_docs.hermitix.server.api.spi.DataAccess;

import java.util.List;

/**
 * CP-1 auth-plugin 入口（docs/03 CP-1 + docs/01 §4/§7/§10）。
 * start：读配置 → 取 DataAccess SPI → 注册+断言全部 mapper（M-2 教训）→ Flyway 迁移（独立 history）→
 * 建 AuthServiceImpl → 登记路由 → 注册 AuthService/健康探针。失败快速失败 ApiException(INTERNAL)。
 * stop：反注册 AuthService（宿主统一清理监听/健康）。
 */
public final class AuthPlugin implements Plugin {

    public static final String PLUGIN_ID = "auth-plugin";

    /** 本插件全部 mapper（含断言全部已注册，FP-C34）。 */
    private static final List<Class<?>> OWN_MAPPERS = AuthMappers.all();

    /** Flyway history 表按插件命名空间独立（01 §7；号段插件内唯一天然无冲突）。 */
    private static final String HISTORY_TABLE = "flyway_schema_history_auth_plugin";

    private volatile AuthServiceImpl service;

    /** start 缓存宿主持有上下文，供 stop 反注册（api stop() 无参，CP-3 同款）。 */
    private volatile PluginContext hostCtx;

    @Override
    public void start(PluginContext ctx) {
        try {
            this.hostCtx = ctx;
            AuthPluginConfig settings = AuthPluginConfig.load(ctx.config(), ctx.pluginId());
            DataAccess data = ctx.service(DataAccess.class);
            data.registerMappers(OWN_MAPPERS);
            data.assertMappersRegistered(OWN_MAPPERS);
            data.migrate(List.of("classpath:db/migration"), HISTORY_TABLE);
            EventBus events = ctx.events();
            CacheService cache = ctx.service(CacheService.class);
        AuthServiceImpl impl = new AuthServiceImpl(data, settings, events, cache);
            this.service = impl;
            AuthEndpoints.register(ctx.router(), impl, impl.guard());
            ctx.registerService(AuthService.class, impl);
            ctx.registerHealth(new AuthHealthCheck(data));
        } catch (ApiException failure) {
            this.service = null;
            throw failure;
        } catch (RuntimeException failure) {
            this.service = null;
            throw new ApiException(ErrorCode.INTERNAL, "auth-plugin 启动失败: " + failure.getMessage(), failure);
        }
    }

    @Override
    public void stop() {
        PluginContext ctx = this.hostCtx;
        this.hostCtx = null;
        this.service = null;
        if (ctx != null) {
            ctx.unregisterService(AuthService.class);
        }
    }

    public AuthServiceImpl service() {
        return service;
    }
}

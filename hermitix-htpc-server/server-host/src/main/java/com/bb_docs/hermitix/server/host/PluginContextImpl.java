package com.bb_docs.hermitix.server.host;

import com.bb_docs.hermitix.server.api.event.EventBus;
import com.bb_docs.hermitix.server.api.health.HealthCheck;
import com.bb_docs.hermitix.server.api.http.Router;
import com.bb_docs.hermitix.server.api.plugin.Plugin;
import com.bb_docs.hermitix.server.api.plugin.PluginContext;
import com.bb_docs.hermitix.server.api.plugin.PluginDescriptor;
import com.bb_docs.hermitix.server.api.spi.AuthService;
import com.bb_docs.hermitix.server.api.spi.ConfigService;

import java.time.Instant;

/** 宿主持有的 PluginContext 实现。 */
public final class PluginContextImpl implements PluginContext {

    private final LoadedPlugin plugin;
    private final ServiceRegistry registry;
    private final Router router;
    private final EventBus events;
    private final AuthService auth;

    public PluginContextImpl(LoadedPlugin plugin, ServiceRegistry registry, Router router, EventBus events, AuthService auth) {
        this.plugin = plugin;
        this.registry = registry;
        this.router = router;
        this.events = events;
        this.auth = auth;
    }

    @Override
    public String pluginId() {
        return plugin.descriptor().id();
    }

    @Override
    public PluginDescriptor descriptor() {
        return plugin.descriptor();
    }

    @Override
    public Instant startedAt() {
        return Instant.now();
    }

    @Override
    public Router router() {
        return router;
    }

    @Override
    @SuppressWarnings("unchecked")
    public ConfigService config() {
        return (ConfigService) registry.require(ConfigService.class);
    }

    @Override
    @SuppressWarnings("unchecked")
    public <T> T service(Class<T> spiType) {
        return (T) registry.require(spiType);
    }

    @Override
    public void registerService(Class<?> spiType, Object implementation) {
        registry.register(spiType, implementation);
    }

    @Override
    public void unregisterService(Class<?> spiType) {
        registry.unregister(spiType);
    }

    @Override
    public EventBus events() {
        // 惰性解析：event-plugin 启动后注册的 VersionedEventBus 优先（P2-02），否则回落宿主内置总线
        if (registry.has(EventBus.class)) {
            return (EventBus) registry.require(EventBus.class);
        }
        return events;
    }

    @Override
    public void registerHealth(HealthCheck check) {
        // health-plugin 在场则前转到它的聚合器（业务插件 describes depends=health 保证其先启动）；否则宿主兜底收纳
        if (registry.has(com.bb_docs.hermitix.server.api.health.HealthSink.class)) {
            registry.require(com.bb_docs.hermitix.server.api.health.HealthSink.class).registerHealthCheck(check);
        } else {
            HealthRegistry.register(check);
        }
    }

    /**
     * 认证服务：**从服务注册表动态解析**（不取启动期快照）。
     * <p>原因：宿主在同一批里启动所有插件，auth-plugin 注册 AuthService 发生在其它插件 start 之后，
     * 启动期快照必为 null（实测导致 lobby-plugin NPE 启动失败）。动态解析保证任何时刻取到当前可用实现。
     */
    @Override
    public AuthService auth() {
        if (registry.has(AuthService.class)) {
            return registry.require(AuthService.class);
        }
        return auth;
    }

    public Plugin pluginInstance() {
        return plugin.instance();
    }
}

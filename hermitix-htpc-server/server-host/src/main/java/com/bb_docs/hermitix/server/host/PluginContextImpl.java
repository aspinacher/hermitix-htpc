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

    @Override
    public AuthService auth() {
        return auth;
    }

    public Plugin pluginInstance() {
        return plugin.instance();
    }
}

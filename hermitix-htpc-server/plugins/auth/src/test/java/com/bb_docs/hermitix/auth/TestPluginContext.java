package com.bb_docs.hermitix.auth;

import com.bb_docs.hermitix.server.api.event.EventBus;
import com.bb_docs.hermitix.server.api.health.HealthCheck;
import com.bb_docs.hermitix.server.api.http.Router;
import com.bb_docs.hermitix.server.api.plugin.PluginContext;
import com.bb_docs.hermitix.server.api.plugin.PluginDescriptor;
import com.bb_docs.hermitix.server.api.spi.AuthService;
import com.bb_docs.hermitix.server.api.spi.ConfigService;
import com.bb_docs.hermitix.server.api.spi.DataAccess;

import java.time.Instant;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Optional;

/** 测试用 PluginContext：config 由 Map 提供；service 返回预置服务；Router/EventBus 可注入记录器。 */
final class TestPluginContext implements PluginContext {

    private final String pluginId;
    private final Map<String, String> settings;
    private final Map<Class<?>, Object> services = new LinkedHashMap<>();
    private final List<HealthCheck> healthChecks = new ArrayList<>();
    private final TestRouter router = new TestRouter();
    private final TestEventBus events = new TestEventBus();

    TestPluginContext(String pluginId, Map<String, String> settings) {
        this.pluginId = pluginId;
        this.settings = settings;
    }

    void withService(Class<?> spi, Object impl) {
        services.put(spi, impl);
    }

    @Override
    public String pluginId() {
        return pluginId;
    }

    @Override
    public PluginDescriptor descriptor() {
        return new PluginDescriptor(pluginId, AuthPlugin.class.getName(), "0.1.0", "bb_docs",
                List.of(new PluginDescriptor.Dependency("config-plugin", "0"), new PluginDescriptor.Dependency("data-plugin", "0")), "1.0.0");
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
    public ConfigService config() {
        return new ConfigService() {
            @Override
            public Optional<String> get(String pluginId, String key) {
                return Optional.ofNullable(settings.get(key));
            }

            @Override
            public String get(String pluginId, String key, String defaultValue) {
                return settings.getOrDefault(key, defaultValue);
            }

            @Override
            public Map<String, String> namespace(String pluginId) {
                return Map.copyOf(settings);
            }

            @Override
            public AutoCloseable onChange(String pluginId, Runnable listener) {
                return () -> {
                };
            }
        };
    }

    @Override
    @SuppressWarnings("unchecked")
    public <T> T service(Class<T> spiType) {
        return (T) services.get(spiType);
    }

    @Override
    public EventBus events() {
        return events;
    }

    @Override
    public void registerHealth(HealthCheck check) {
        healthChecks.add(check);
    }

    @Override
    public AuthService auth() {
        return (AuthService) services.get(AuthService.class);
    }

    @Override
    public void registerService(Class<?> spiType, Object implementation) {
        services.put(spiType, implementation);
    }

    @Override
    public void unregisterService(Class<?> spiType) {
        services.remove(spiType);
    }

    Map<Class<?>, Object> services() {
        return services;
    }

    List<HealthCheck> healthChecks() {
        return healthChecks;
    }

    TestRouter routerRef() {
        return router;
    }

    TestEventBus eventsRef() {
        return events;
    }
}

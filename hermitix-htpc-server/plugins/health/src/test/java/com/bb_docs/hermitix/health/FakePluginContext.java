package com.bb_docs.hermitix.health;

import com.bb_docs.hermitix.server.api.event.EventBus;
import com.bb_docs.hermitix.server.api.health.HealthCheck;
import com.bb_docs.hermitix.server.api.http.Router;
import com.bb_docs.hermitix.server.api.plugin.PluginContext;
import com.bb_docs.hermitix.server.api.plugin.PluginDescriptor;
import com.bb_docs.hermitix.server.api.spi.AuthService;
import com.bb_docs.hermitix.server.api.spi.ConfigService;

import java.time.Instant;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/** 测试替身：宿主持有的插件上下文（未用方法显式抛 UnsupportedOperationException）。 */
final class FakePluginContext implements PluginContext {

    final FakeRouter router = new FakeRouter();
    final List<HealthCheck> registered = new ArrayList<>();
    final Map<Class<?>, Object> services = new LinkedHashMap<>();

    @Override
    public String pluginId() {
        return "health";
    }

    @Override
    public PluginDescriptor descriptor() {
        return new PluginDescriptor("health",
                "com.bb_docs.hermitix.health.HealthPlugin",
                "0.1.0",
                "bb_docs",
                List.of(),
                "1.0.0");
    }

    @Override
    public Instant startedAt() {
        return Instant.EPOCH;
    }

    @Override
    public Router router() {
        return router;
    }

    @Override
    public void registerHealth(HealthCheck check) {
        registered.add(check);
    }

    @Override
    public <T> T service(Class<T> spiType) {
        throw new UnsupportedOperationException("service: " + spiType.getName());
    }

    @Override
    public EventBus events() {
        throw new UnsupportedOperationException("events");
    }

    @Override
    public ConfigService config() {
        throw new UnsupportedOperationException("config");
    }

    @Override
    public AuthService auth() {
        throw new UnsupportedOperationException("auth");
    }

    @Override
    public void registerService(Class<?> spiType, Object implementation) {
        services.put(spiType, implementation);
    }

    @Override
    public void unregisterService(Class<?> spiType) {
        services.remove(spiType);
    }
}

package com.bb_docs.hermitix.data;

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
import java.util.Optional;

/** 测试用 PluginContext（只实现 data-plugin 实际使用的面）。 */
final class FakePluginContext implements PluginContext {

    private final String pluginId;

    private final ConfigService config;

    private final List<HealthCheck> healthChecks = new ArrayList<>();

    private final Map<Class<?>, Object> services = new LinkedHashMap<>();

    FakePluginContext(String pluginId, Map<String, String> settings) {
        this.pluginId = pluginId;
        this.config = new MapConfigService(settings);
    }

    @Override
    public String pluginId() {
        return pluginId;
    }

    @Override
    public PluginDescriptor descriptor() {
        return new PluginDescriptor(pluginId, DataPlugin.class.getName(), "0.1.0", "bb_docs",
                List.of(), "1.0.0");
    }

    @Override
    public Instant startedAt() {
        return Instant.now();
    }

    @Override
    public Router router() {
        return null;
    }

    @Override
    public ConfigService config() {
        return config;
    }

    @Override
    public <T> T service(Class<T> spiType) {
        return null;
    }

    @Override
    public EventBus events() {
        return null;
    }

    @Override
    public void registerHealth(HealthCheck check) {
        healthChecks.add(check);
    }

    @Override
    public AuthService auth() {
        return null;
    }

    @Override
    public void registerService(Class<?> spiType, Object implementation) {
        services.put(spiType, implementation);
    }

    @Override
    public void unregisterService(Class<?> spiType) {
        services.remove(spiType);
    }

    List<HealthCheck> healthChecks() {
        return healthChecks;
    }

    private static final class MapConfigService implements ConfigService {

        private final Map<String, String> settings;

        private MapConfigService(Map<String, String> settings) {
            this.settings = settings;
        }

        @Override
        public Optional<String> get(String pluginId, String key) {
            return Optional.ofNullable(settings.get(key));
        }

        @Override
        public String get(String pluginId, String key, String defaultValue) {
            String value = settings.get(key);
            return value == null ? defaultValue : value;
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
    }
}

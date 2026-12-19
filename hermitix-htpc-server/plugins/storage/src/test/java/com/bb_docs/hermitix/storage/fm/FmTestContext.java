package com.bb_docs.hermitix.storage.fm;

import com.bb_docs.hermitix.server.api.event.EventBus;
import com.bb_docs.hermitix.server.api.event.ServerEvent;
import com.bb_docs.hermitix.server.api.health.HealthCheck;
import com.bb_docs.hermitix.server.api.http.Router;
import com.bb_docs.hermitix.server.api.plugin.PluginContext;
import com.bb_docs.hermitix.server.api.plugin.PluginDescriptor;
import com.bb_docs.hermitix.server.api.spi.AuthService;
import com.bb_docs.hermitix.server.api.spi.ConfigService;

import java.time.Instant;
import java.util.LinkedHashMap;
import java.util.Map;
import java.util.function.Consumer;

/**
 * Minimal PluginContext fake for FM endpoint/permission tests: registers the fake AuthService,
 * records published events, serves config defaults. Mirrors the media/vision test-ctx convention.
 */
final class FmTestContext implements PluginContext {

    private final Map<Class<?>, Object> services = new LinkedHashMap<>();
    final java.util.List<ServerEvent> published = new java.util.ArrayList<>();
    private final Router router = new FmTestRouter();
    // 2026-12-19 文件管理域批（追加式）：配置覆盖表（fs.root 等测试注入；缺省空=恒回落 defaultValue，既有测试零影响）
    final Map<String, String> configOverrides = new LinkedHashMap<>();

    FmTestContext(AuthService auth) {
        services.put(AuthService.class, auth);
    }

    @Override
    public String pluginId() {
        return "storage-plugin";
    }

    @Override
    public PluginDescriptor descriptor() {
        return new PluginDescriptor("storage-plugin", "StoragePlugin", "0.1.0", "bb_docs",
                java.util.List.of(), "1.0.0");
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
            public java.util.Optional<String> get(String pluginId, String key) {
                return java.util.Optional.empty();
            }

            @Override
            public String get(String pluginId, String key, String defaultValue) {
                String overridden = configOverrides.get(pluginId + ":" + key);
                return overridden != null ? overridden : defaultValue;
            }

            @Override
            public Map<String, String> namespace(String pluginId) {
                return Map.of();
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
    public void registerService(Class<?> spiType, Object implementation) {
        services.put(spiType, implementation);
    }

    @Override
    public void unregisterService(Class<?> spiType) {
        services.remove(spiType);
    }

    @Override
    public EventBus events() {
        return new EventBus() {
            @Override
            public <E extends ServerEvent> void publish(E event) {
                published.add(event);
            }

            @Override
            public <E extends ServerEvent> AutoCloseable subscribe(Class<E> type, Consumer<E> listener) {
                return () -> {
                };
            }
        };
    }

    @Override
    public void registerHealth(HealthCheck check) {
        // no-op for tests
    }

    @Override
    public AuthService auth() {
        return service(AuthService.class);
    }
}

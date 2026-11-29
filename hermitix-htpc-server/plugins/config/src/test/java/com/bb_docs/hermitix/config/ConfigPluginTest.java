package com.bb_docs.hermitix.config;

import com.bb_docs.hermitix.server.api.event.EventBus;
import com.bb_docs.hermitix.server.api.health.HealthCheck;
import com.bb_docs.hermitix.server.api.http.Router;
import com.bb_docs.hermitix.server.api.plugin.PluginContext;
import com.bb_docs.hermitix.server.api.plugin.PluginDescriptor;
import com.bb_docs.hermitix.server.api.spi.AuthService;
import com.bb_docs.hermitix.server.api.spi.ConfigService;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.time.Instant;
import java.util.List;
import java.util.Optional;

import static org.junit.jupiter.api.Assertions.*;

/** ConfigPlugin 生命周期单测：start 注册 / stop 反注册 / 缺文件不致命 / 必填快速失败。 */
class ConfigPluginTest {

    @TempDir(factory = WorkspaceTempDir.class)
    Path tmp;

    @AfterEach
    void clearProps() {
        System.clearProperty("hermitix.config");
        System.clearProperty("hermitix.config.required");
    }

    /** PluginContext 替身：config-plugin 不依赖宿主其余能力（router/events/auth 返回空壳）。 */
    private static final class StubPluginContext implements PluginContext {
        private final String id;

        StubPluginContext(String id) {
            this.id = id;
        }

        @Override
        public String pluginId() {
            return id;
        }

        @Override
        public PluginDescriptor descriptor() {
            return new PluginDescriptor(id, "com.bb_docs.hermitix.config.ConfigPlugin",
                    "0.1.0", "bb_docs", List.of(), "1.0.0");
        }

        @Override
        public Instant startedAt() {
            return Instant.EPOCH;
        }

        @Override
        public Router router() {
            return null;
        }

        @Override
        public ConfigService config() {
            return null;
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
            // 健康注册交由宿主汇总（CP-8），此处空实现
        }

        @Override
        public AuthService auth() {
            return null;
        }

        @Override
        public void registerService(Class<?> spiType, Object implementation) {
            // 宿主注册路由由宿主持有（此处空实现，断言走 ConfigPlugin.registry()）
        }

        @Override
        public void unregisterService(Class<?> spiType) {
        }
    }

    private Path writeYml(String content) throws IOException {
        Path f = tmp.resolve("application.yml");
        Files.writeString(f, content);
        return f;
    }

    private static final String YML = """
            server:
              port: 8080
            plugins:
              media:
                db:
                  url: jdbc:mysql://localhost:3306/hermitix_media
            """;

    @Test
    void startRegistersConfigServiceAndStopUnregisters() throws Exception {
        Path f = writeYml(YML);
        System.setProperty("hermitix.config", f.toString());

        ConfigPlugin plugin = new ConfigPlugin();
        plugin.start(new StubPluginContext("config-plugin"));

        ServiceRegistry registry = plugin.registry();
        ConfigService cfg = registry.require(ConfigService.class);
        assertSame(cfg, plugin.configService());
        assertTrue(registry.contains(ServiceRegistry.class));
        assertEquals("8080", cfg.get("media", "server.port").orElseThrow());
        assertEquals("jdbc:mysql://localhost:3306/hermitix_media", cfg.get("media", "db.url").orElseThrow());

        plugin.stop();
        assertNull(registry.get(ConfigService.class));
        assertNull(plugin.configService());
        assertEquals(0, registry.size());
        // 反注册后 require 快速失败（对齐 PluginContext.service 语义）
        assertThrows(IllegalStateException.class, () -> registry.require(ConfigService.class));
    }

    @Test
    void missingConfigFileIsNotFatal() throws Exception {
        // 指向不存在路径：空基线启动（纯 env/Secret 场景可用）
        System.setProperty("hermitix.config", tmp.resolve("absent").resolve("application.yml").toString());

        ConfigPlugin plugin = new ConfigPlugin();
        plugin.start(new StubPluginContext("config-plugin"));

        ConfigService cfg = plugin.registry().require(ConfigService.class);
        assertEquals(Optional.empty(), cfg.get("media", "db.url"));
        assertEquals("jdbc:fallback", cfg.get("media", "db.url", "jdbc:fallback"));
        plugin.stop();
    }

    @Test
    void requiredKeysFailFastOnStart() throws Exception {
        Path f = writeYml(YML);
        System.setProperty("hermitix.config", f.toString());
        System.setProperty("hermitix.config.required", "server.port,plugins.media.db.password");

        ConfigPlugin plugin = new ConfigPlugin();
        IllegalStateException ex = assertThrows(IllegalStateException.class,
                () -> plugin.start(new StubPluginContext("config-plugin")));
        assertTrue(ex.getMessage().contains("plugins.media.db.password"));
        // 失败即未注册
        assertNull(plugin.registry().get(ConfigService.class));

        // 去掉缺失项后可正常启动
        System.setProperty("hermitix.config.required", "server.port");
        plugin.start(new StubPluginContext("config-plugin"));
        assertEquals("8080", plugin.registry().require(ConfigService.class)
                .get("media", "server.port").orElseThrow());
        plugin.stop();
    }

    @Test
    void locatePrefersSystemPropertyThenEnv() throws Exception {
        // 系统属性优先
        Path f = writeYml(YML);
        System.setProperty("hermitix.config", f.toString());
        assertEquals(f, ConfigPlugin.locate());
        // 环境变量（无系统属性时）：HERMITIX_CONFIG 由容器注入，真实 env 未设时不应命中外部位
        System.clearProperty("hermitix.config");
        Path fallback = ConfigPlugin.locate();
        assertNotNull(fallback);
        assertTrue(fallback.getFileName().toString().endsWith("application.yml"));
    }
}

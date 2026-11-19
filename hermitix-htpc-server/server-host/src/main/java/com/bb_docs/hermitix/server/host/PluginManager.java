package com.bb_docs.hermitix.server.host;

import com.bb_docs.hermitix.server.api.event.EventBus;
import com.bb_docs.hermitix.server.api.http.Router;
import com.bb_docs.hermitix.server.api.plugin.Plugin;
import com.bb_docs.hermitix.server.api.plugin.PluginContext;
import com.bb_docs.hermitix.server.api.plugin.PluginDescriptor;
import com.bb_docs.hermitix.server.api.spi.AuthService;

import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.LinkedHashMap;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Map;
import java.util.Properties;
import java.util.Set;
import java.util.jar.Attributes;

/**
 * 插件管理器（01 §4）：
 * 扫描 plugins/ 目录（jar 或 exploded 目录）→ 读描述符 → 校验（id 唯一/平台版本/依赖可达/拓扑排序）
 * → 独立 ClassLoader 实例化 → start(ctx) → 逆序 stop。
 * 单插件 start 失败标记 FAILED 不拖垮宿主；循环/重复/缺依赖 = 启动失败。
 */
public final class PluginManager {

    public static final String HOST_API_VERSION = "1.0.0";

    private final Path pluginsDir;
    private final ServiceRegistry registry;
    private final List<LoadedPlugin> plugins = new ArrayList<>();
    private final Map<String, LoadedPlugin> byId = new LinkedHashMap<>();

    public PluginManager(Path pluginsDir, ServiceRegistry registry) {
        this.pluginsDir = pluginsDir;
        this.registry = registry;
    }

    public List<LoadedPlugin> load() throws IOException {
        if (!Files.isDirectory(pluginsDir)) {
            return plugins;
        }
        List<Path> candidates = new ArrayList<>();
        try (var stream = Files.list(pluginsDir)) {
            stream.filter(p -> {
                String n = p.getFileName().toString();
                return n.endsWith(".jar") || (Files.isDirectory(p) && !n.startsWith("."));
            }).sorted().forEach(candidates::add);
        }
        for (Path p : candidates) {
            PluginDescriptor d = readDescriptor(p);
            if (byId.containsKey(d.id())) {
                throw new IllegalStateException("插件 id 重复: " + d.id());
            }
            if (!d.compatibleWith(HOST_API_VERSION)) {
                throw new IllegalStateException("插件平台版本不兼容: " + d.id()
                        + " 要求 " + d.platformVersion() + " > 宿主 api " + HOST_API_VERSION);
            }
            LoadedPlugin loaded = new LoadedPlugin(d, p, null);
            plugins.add(loaded);
            byId.put(d.id(), loaded);
        }
        validateDependencies();
        return plugins;
    }

    private PluginDescriptor readDescriptor(Path p) throws IOException {
        if (Files.isDirectory(p)) {
            Path props = p.resolve("plugin.properties");
            if (!Files.exists(props)) {
                throw new IllegalStateException("插件目录缺 plugin.properties: " + p);
            }
            Properties properties = new Properties();
            try (var in = Files.newInputStream(props)) {
                properties.load(in);
            }
            return PluginDescriptor.from(properties);
        }
        Attributes attributes = PluginClassLoader.readManifest(p);
        Properties properties = new Properties();
        attributes.forEach((k, v) -> properties.setProperty(k.toString(), v.toString()));
        return PluginDescriptor.from(properties);
    }

    private void validateDependencies() {
        for (LoadedPlugin plugin : plugins) {
            for (PluginDescriptor.Dependency dep : plugin.descriptor().dependencies()) {
                if (!byId.containsKey(dep.pluginId())) {
                    throw new IllegalStateException("插件依赖缺失: " + plugin.descriptor().id()
                            + " -> " + dep.pluginId());
                }
            }
        }
        List<LoadedPlugin> order = topoOrder();
        plugins.clear();
        plugins.addAll(order);
    }

    /** 拓扑排序（Kahn）；循环依赖抛错。 */
    private List<LoadedPlugin> topoOrder() {
        List<LoadedPlugin> order = new ArrayList<>();
        Set<String> done = new LinkedHashSet<>();
        Set<String> pending = new LinkedHashSet<>(byId.keySet());
        while (!pending.isEmpty()) {
            String ready = null;
                for (String id : pending) {
                    boolean depsDone = byId.get(id).descriptor().dependencies().stream()
                            .allMatch(dep -> done.contains(dep.pluginId()));
                    if (depsDone) {
                        ready = id;
                        break;
                    }
                }
            if (ready == null) {
                throw new IllegalStateException("插件依赖循环或缺失: " + pending);
            }
            order.add(byId.get(ready));
            done.add(ready);
            pending.remove(ready);
        }
        return order;
    }

    /** 按拓扑序 start；单个失败标记 FAILED，宿主继续。 */
    public void startAll(Router router, EventBus events, AuthService auth) {
        for (LoadedPlugin plugin : plugins) {
            if (plugin.state() == PluginState.STARTED || plugin.state() == PluginState.FAILED) {
                continue;
            }
            try {
                PluginClassLoader loader = new PluginClassLoader(plugin.source(),
                        Files.isDirectory(plugin.source()), PluginManager.class.getClassLoader());
                Class<?> clazz = Class.forName(plugin.descriptor().className(), true, loader);
                Plugin instance = (Plugin) clazz.getDeclaredConstructor().newInstance();
                plugin.instance(instance);
                PluginContext ctx = new PluginContextImpl(plugin, registry, router, events, auth);
                com.bb_docs.hermitix.server.host.http.CurrentPlugin.set(plugin.descriptor().id());
                ClassLoader previous = Thread.currentThread().getContextClassLoader();
                Thread.currentThread().setContextClassLoader(loader);
                try {
                    instance.start(ctx);
                } finally {
                    Thread.currentThread().setContextClassLoader(previous);
                    com.bb_docs.hermitix.server.host.http.CurrentPlugin.clear();
                }
                plugin.state(PluginState.STARTED);
                if (registry.has(com.bb_docs.hermitix.server.api.health.PluginStateSink.class)) {
                    registry.require(com.bb_docs.hermitix.server.api.health.PluginStateSink.class)
                            .started(plugin.descriptor().id(), plugin.descriptor().version());
                }
            } catch (Throwable t) {
                plugin.state(PluginState.FAILED);
                plugin.error(String.valueOf(t.getMessage()));
                org.slf4j.LoggerFactory.getLogger(PluginManager.class)
                        .warn("插件启动失败（宿主继续）: {} -> {}", plugin.descriptor().id(), String.valueOf(t));
                if (registry.has(com.bb_docs.hermitix.server.api.health.PluginStateSink.class)) {
                    registry.require(com.bb_docs.hermitix.server.api.health.PluginStateSink.class)
                            .failed(plugin.descriptor().id(), plugin.descriptor().version(), String.valueOf(t));
                }
            }
        }
    }

    public void stopAll() {
        List<LoadedPlugin> reverse = new ArrayList<>(plugins);
        java.util.Collections.reverse(reverse);
        for (LoadedPlugin plugin : reverse) {
            if (plugin.state() != PluginState.STARTED) {
                continue;
            }
            try {
                plugin.instance().stop();
                plugin.state(PluginState.STOPPED);
                notifyState(plugin);
            } catch (Throwable t) {
                plugin.error(String.valueOf(t.getMessage()));
            }
        }
    }

    /** 插件 stop 后通知 health-plugin 的状态清单（经 api 的 PluginStateSink，01 §6）。 */
    private void notifyState(LoadedPlugin plugin) {
        if (!registry.has(com.bb_docs.hermitix.server.api.health.PluginStateSink.class)) {
            return;
        }
        registry.require(com.bb_docs.hermitix.server.api.health.PluginStateSink.class)
                .stopped(plugin.descriptor().id());
    }

    public List<LoadedPlugin> plugins() {
        return plugins;
    }

    public List<String> ids() {
        return plugins.stream().map(p -> p.descriptor().id()).toList();
    }
}

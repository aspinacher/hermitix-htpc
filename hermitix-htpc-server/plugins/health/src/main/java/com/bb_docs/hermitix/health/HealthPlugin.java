package com.bb_docs.hermitix.health;

import com.bb_docs.hermitix.server.api.health.HealthCheck;
import com.bb_docs.hermitix.server.api.health.State;
import com.bb_docs.hermitix.server.api.health.HealthResult;
import com.bb_docs.hermitix.server.api.health.HealthSink;
import com.bb_docs.hermitix.server.api.health.PluginStateSink;
import com.bb_docs.hermitix.server.api.http.Router;
import com.bb_docs.hermitix.server.api.plugin.Plugin;
import com.bb_docs.hermitix.server.api.plugin.PluginContext;

import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

import java.util.List;
import java.util.Map;
import java.util.concurrent.CopyOnWriteArrayList;

/**
 * CP-8 health-plugin 入口（03 CP-8）：start 登记 GET /health、GET /plugins、GET /metrics
 * 三个公开路由；自身探针与清单入册；stop 反注册全部探针，自身状态置 STOPPED。
 */
public class HealthPlugin implements Plugin, HealthService, PluginStateSink, HealthSink {

    public static final String PLUGIN_ID = "health";
    public static final String PLUGIN_VERSION = "0.1.0";
    public static final String ROUTE_HEALTH = "/health";
    public static final String ROUTE_PLUGINS = "/plugins";
    public static final String ROUTE_METRICS = "/metrics";

    private static final Logger LOG = LoggerFactory.getLogger(HealthPlugin.class);

    private final HealthRegistry registry = new HealthRegistry();
    private final PluginInventory inventory = new PluginInventory();
    private final MetricsRegistry metrics = new MetricsRegistry();
    private final List<String> routes = new CopyOnWriteArrayList<>();

    private volatile boolean running;
    private volatile String selfId = PLUGIN_ID;
    private volatile String selfVersion = PLUGIN_VERSION;

    /** start 缓存宿主持有上下文，供 stop 反注册（api stop() 无参）。 */
    private volatile PluginContext hostCtx;
    /** CP-9 跨插件消费：UserLoggedIn 计数（auth 发布 → health 消费）。 */
    private final java.util.concurrent.atomic.AtomicLong userLogins = new java.util.concurrent.atomic.AtomicLong();
    private final List<AutoCloseable> subscription = new CopyOnWriteArrayList<>();

    @Override
    public void start(PluginContext ctx) {
        this.hostCtx = ctx;
        Router router = ctx.router();
        router.get(ROUTE_HEALTH, Metrics.timed(metrics, ROUTE_HEALTH,
                new HealthHandler(registry, inventory, metrics)));
        router.get(ROUTE_PLUGINS, Metrics.timed(metrics, ROUTE_PLUGINS,
                new PluginsHandler(inventory)));
        router.get(ROUTE_METRICS, Metrics.timed(metrics, ROUTE_METRICS,
                new MetricsHandler(metrics)));
        routes.addAll(List.of(ROUTE_HEALTH, ROUTE_PLUGINS, ROUTE_METRICS));

        selfId = pluginId(ctx);
        selfVersion = pluginVersion(ctx);
        inventory.started(selfId, selfVersion);
        registry.register(new HealthCheck() {
            @Override
            public String name() {
                return PLUGIN_ID;
            }

            @Override
            public HealthResult check() {
                Map<String, Object> m = new java.util.LinkedHashMap<>();
                m.put("userLogins", userLogins.get());
                return new HealthResult(State.UP, "health-plugin running", m);
            }
        });
        running = true;
        ctx.registerService(HealthService.class, this);
        ctx.registerService(PluginStateSink.class, this);
        ctx.registerService(HealthSink.class, this);
        // CP-9 跨插件消费验证：auth 发布 UserLoggedIn → health 计数（/health metrics.userLogins 可见）
        try {
            AutoCloseable sub = ctx.events().subscribe(com.bb_docs.hermitix.server.api.event.ServerEvent.UserLoggedIn.class,
                    event -> userLogins.incrementAndGet());
            if (subscription != null) {
                subscription.add(sub);
            }
        } catch (Exception subscribeFailure) {
            LOG.warn("订阅 UserLoggedIn 失败（事件计数不可用，不影响健康聚合）: {}", subscribeFailure.getMessage());
        }
        LOG.info("health-plugin started: id={}, version={}, routes={}, selfCheck={}",
                selfId, selfVersion, routes, PLUGIN_ID);
    }

    @Override
    public void stop() {
        if (hostCtx != null) {
            hostCtx.unregisterService(HealthService.class);
        }
        for (AutoCloseable sub : subscription) {
            try {
                sub.close();
            } catch (Exception ignored) {
                // 反注册失败不影响停机
            }
        }
        subscription.clear();
        registry.clear();
        routes.clear();
        inventory.stopped(selfId);
        running = false;
        LOG.info("health-plugin stopped: registry cleared, self state=STOPPED");
    }

    @Override
    public HealthRegistry registry() {
        return registry;
    }

    @Override
    public PluginInventory inventory() {
        return inventory;
    }

    @Override
    public MetricsRegistry metrics() {
        return metrics;
    }

    @Override
    public boolean isRunning() {
        return running;
    }

    @Override
    public void registerHealthCheck(HealthCheck check) {
        registry.register(check);
    }

    @Override
    public void unregisterHealthCheck(String name) {
        registry.unregister(name);
    }

    @Override
    public void started(String pluginId, String version) {
        inventory.started(pluginId, version);
    }

    @Override
    public void stopped(String pluginId) {
        inventory.stopped(pluginId);
    }

    @Override
    public void failed(String pluginId, String version, String error) {
        inventory.failed(pluginId, version);
    }

    private static String pluginId(PluginContext ctx) {
        if (ctx.pluginId() != null && !ctx.pluginId().isBlank()) {
            return ctx.pluginId();
        }
        if (ctx.descriptor() != null && ctx.descriptor().id() != null && !ctx.descriptor().id().isBlank()) {
            return ctx.descriptor().id();
        }
        return PLUGIN_ID;
    }

    private static String pluginVersion(PluginContext ctx) {
        if (ctx.descriptor() != null && ctx.descriptor().version() != null && !ctx.descriptor().version().isBlank()) {
            return ctx.descriptor().version();
        }
        return PLUGIN_VERSION;
    }
}

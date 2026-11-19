package com.bb_docs.hermitix.health;

import com.bb_docs.hermitix.server.api.health.HealthCheck;
import com.bb_docs.hermitix.server.api.health.HealthResult;
import com.bb_docs.hermitix.server.api.http.HttpHandler;

import org.junit.jupiter.api.Test;

import java.nio.charset.StandardCharsets;
import java.util.List;
import java.util.Map;

import static org.junit.jupiter.api.Assertions.*;

/** 插件生命周期：start 登记三个公开路由 + 自检探针 + 清单；stop 反注册（宿主冒烟留待 P0-10）。 */
@SuppressWarnings("unchecked")
class HealthPluginTest {

    private final FakePluginContext ctx = new FakePluginContext();
    private final HealthPlugin plugin = new HealthPlugin();

    @Test
    void startRegistersThreePublicRoutes() {
        plugin.start(ctx);
        assertTrue(plugin.isRunning());
        assertNotNull(ctx.router.handler("GET", "/health"));
        assertNotNull(ctx.router.handler("GET", "/plugins"));
        assertNotNull(ctx.router.handler("GET", "/metrics"));
        assertTrue(ctx.router.wsPaths.isEmpty());
        assertEquals(1, plugin.registry().size());
        assertEquals(List.of("health"), plugin.registry().names());
        assertEquals(1, plugin.inventory().size());
        assertEquals(PluginState.STARTED, plugin.inventory().list().get(0).state());
    }

    @Test
    void startThenInvokeHealthEndpointEndToEnd() throws Exception {
        plugin.start(ctx);
        FakeHttpExchange ex = new FakeHttpExchange("/health");
        ctx.router.handler("GET", "/health").handle(ex);
        assertEquals(200, ex.response().jsonStatus);
        Map<String, Object> body = (Map<String, Object>) ex.response().jsonBody;
        assertEquals("UP", body.get("readiness"));
        assertEquals("UP", body.get("liveness"));
        assertEquals(Map.of("id", "health", "version", "0.1.0", "state", "STARTED"),
                ((List<?>) body.get("plugins")).get(0));
        Map<String, Object> checks = (Map<String, Object>) body.get("checks");
        assertEquals("UP", ((Map<String, Object>) checks.get("health")).get("state"));
        assertEquals(1, plugin.metrics().counterValue(Metrics.HTTP_REQUESTS, Map.of("route", "/health")));
        assertEquals(1, plugin.metrics().timerCount(Metrics.HTTP_REQUEST_DURATION, Map.of("route", "/health")));
    }

    @Test
    void startThenInvokePluginsAndMetricsEndpoints() throws Exception {
        plugin.start(ctx);
        FakeHttpExchange p = new FakeHttpExchange("/plugins");
        ctx.router.handler("GET", "/plugins").handle(p);
        assertEquals(200, p.response().jsonStatus);
        assertEquals(1, ((List<?>) p.response().jsonBody).size());

        FakeHttpExchange m = new FakeHttpExchange("/metrics");
        ctx.router.handler("GET", "/metrics").handle(m);
        assertEquals(200, m.response().rawStatus);
        String text = new String(m.response().rawBody, StandardCharsets.UTF_8);
        assertTrue(text.contains("hermitix_http_requests_total"));
    }

    @Test
    void stopUnregistersProbesAndMarksSelfStopped() {
        plugin.start(ctx);
        plugin.stop();
        assertFalse(plugin.isRunning());
        assertEquals(0, plugin.registry().size());
        assertTrue(plugin.registry().runAll().isEmpty());
        List<PluginRecord> list = plugin.inventory().list();
        assertEquals(1, list.size());
        assertEquals("health", list.get(0).id());
        assertEquals(PluginState.STOPPED, list.get(0).state());
    }

    @Test
    void stopIsIdempotent() {
        plugin.start(ctx);
        plugin.stop();
        plugin.stop();
        assertEquals(0, plugin.registry().size());
        assertEquals(PluginState.STOPPED, plugin.inventory().list().get(0).state());
    }

    @Test
    void healthServiceExposesSharedInstances() {
        plugin.start(ctx);
        HealthService svc = plugin;
        assertSame(plugin.registry(), svc.registry());
        assertSame(plugin.inventory(), svc.inventory());
        assertSame(plugin.metrics(), svc.metrics());
    }

    @Test
    void readinessTurnsRedWhenRegisteredProbeGoesDown() throws Exception {
        plugin.start(ctx);
        // 模拟宿主经 HealthService 收纳外部插件探针（P0-10 接线后的路径）
        plugin.registry().register(new HealthCheck() {
            @Override
            public String name() {
                return "media";
            }

            @Override
            public HealthResult check() {
                return HealthResult.down("storage offline");
            }
        });
        FakeHttpExchange ex = new FakeHttpExchange("/health");
        ctx.router.handler("GET", "/health").handle(ex);
        assertEquals(503, ex.response().jsonStatus);
        assertEquals("DOWN", ((Map<String, Object>) ex.response().jsonBody).get("status"));
        assertEquals(1, plugin.metrics().counterValue(Metrics.HEALTH_CHECK_FAILURES,
                Map.of("readiness", "DOWN")));
    }
}

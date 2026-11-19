package com.bb_docs.hermitix.health;

import com.bb_docs.hermitix.server.api.health.HealthCheck;
import com.bb_docs.hermitix.server.api.health.HealthResult;
import com.bb_docs.hermitix.server.api.health.State;
import com.bb_docs.hermitix.server.api.http.HttpHandler;
import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;

import org.junit.jupiter.api.Test;

import java.nio.charset.StandardCharsets;
import java.util.List;
import java.util.Map;

import static org.junit.jupiter.api.Assertions.*;

/** /health、/plugins、/metrics 三个 handler 的行为与边界（空清单/降级/宕机/指标装饰）。 */
@SuppressWarnings("unchecked")
class HealthEndpointTest {

    private final HealthRegistry registry = new HealthRegistry();
    private final PluginInventory inventory = new PluginInventory();
    private final MetricsRegistry metrics = new MetricsRegistry();
    private final ObjectMapper mapper = new ObjectMapper();

    private static HealthCheck checkOf(String name, State state) {
        return new HealthCheck() {
            @Override
            public String name() {
                return name;
            }

            @Override
            public HealthResult check() {
                return new HealthResult(state, name + " detail", Map.of());
            }
        };
    }

    private static Map<String, Object> bodyOf(FakeHttpExchange ex) {
        return (Map<String, Object>) ex.response().jsonBody;
    }

    @Test
    void healthHandlerEmptyRegistryReturnsUp200() {
        FakeHttpExchange ex = new FakeHttpExchange("/health");
        new HealthHandler(registry, inventory, metrics).handle(ex);
        assertTrue(ex.response().jsonCalled);
        assertEquals(200, ex.response().jsonStatus);
        Map<String, Object> body = bodyOf(ex);
        assertEquals("UP", body.get("status"));
        assertEquals("UP", body.get("liveness"));
        assertEquals("UP", body.get("readiness"));
        assertEquals(List.of(), body.get("plugins"));
        assertEquals(Map.of(), body.get("checks"));
    }

    @Test
    void healthHandlerDegradedCheckMarksReadinessDegraded() {
        inventory.started("media", "0.2.0");
        registry.register(checkOf("media", State.DEGRADED));
        FakeHttpExchange ex = new FakeHttpExchange("/health");
        new HealthHandler(registry, inventory, metrics).handle(ex);
        assertEquals(200, ex.response().jsonStatus);
        Map<String, Object> body = bodyOf(ex);
        assertEquals("DEGRADED", body.get("readiness"));
        assertEquals("DEGRADED", body.get("status"));
        assertEquals(1, ((List<?>) body.get("plugins")).size());
        Map<String, Object> checks = (Map<String, Object>) body.get("checks");
        assertEquals("DEGRADED", ((Map<String, Object>) checks.get("media")).get("state"));
        assertEquals(1, metrics.counterValue(Metrics.HEALTH_CHECK_FAILURES,
                Map.of("readiness", "DEGRADED")));
    }

    @Test
    void healthHandlerDownCheckReturns503() {
        registry.register(checkOf("db", State.DOWN));
        FakeHttpExchange ex = new FakeHttpExchange("/health");
        new HealthHandler(registry, inventory, metrics).handle(ex);
        assertEquals(503, ex.response().jsonStatus);
        assertEquals("DOWN", bodyOf(ex).get("status"));
    }

    @Test
    void healthHandlerAggregatesMultiplePlugins() {
        registry.register(checkOf("db", State.UP));
        registry.register(checkOf("cache", State.DEGRADED));
        registry.register(checkOf("media", State.DOWN));
        FakeHttpExchange ex = new FakeHttpExchange("/health");
        new HealthHandler(registry, inventory, metrics).handle(ex);
        assertEquals("DOWN", bodyOf(ex).get("readiness"));
        assertEquals(503, ex.response().jsonStatus);
        assertEquals(3, ((Map<String, Object>) bodyOf(ex).get("checks")).size());
    }

    @Test
    void pluginsHandlerListsIdVersionState() {
        inventory.started("health", "0.1.0");
        inventory.started("media", "0.2.0");
        FakeHttpExchange ex = new FakeHttpExchange("/plugins");
        new PluginsHandler(inventory).handle(ex);
        assertEquals(200, ex.response().jsonStatus);
        List<?> list = (List<?>) ex.response().jsonBody;
        assertEquals(2, list.size());
        assertEquals(Map.of("id", "health", "version", "0.1.0", "state", "STARTED"), list.get(0));
        assertEquals(Map.of("id", "media", "version", "0.2.0", "state", "STARTED"), list.get(1));
    }

    @Test
    void inventoryKeepsStoppedPluginVisibleAsStopped() {
        inventory.started("media", "0.2.0");
        inventory.stopped("media");
        FakeHttpExchange ex = new FakeHttpExchange("/plugins");
        new PluginsHandler(inventory).handle(ex);
        assertEquals("STOPPED", ((Map<String, Object>) ((List<?>) ex.response().jsonBody).get(0)).get("state"));
    }

    @Test
    void metricsHandlerWritesPrometheusTextBody() {
        metrics.increment(Metrics.HTTP_REQUESTS, Map.of("route", "/health"), 1);
        FakeHttpExchange ex = new FakeHttpExchange("/metrics");
        new MetricsHandler(metrics).handle(ex);
        assertTrue(ex.response().rawCalled);
        assertEquals(200, ex.response().rawStatus);
        assertEquals("text/plain; version=0.0.4", ex.response().rawContentType);
        String text = new String(ex.response().rawBody, StandardCharsets.UTF_8);
        assertTrue(text.contains("hermitix_http_requests_total"));
    }

    @Test
    void metricsHandlerEmptyRegistryWritesEmptyBody() {
        FakeHttpExchange ex = new FakeHttpExchange("/metrics");
        new MetricsHandler(metrics).handle(ex);
        assertEquals("", new String(ex.response().rawBody, StandardCharsets.UTF_8));
        assertEquals("text/plain; version=0.0.4", ex.response().rawContentType);
    }

    @Test
    void timedDecoratorRecordsCountAndDuration() throws Exception {
        HttpHandler delegate = exchange -> exchange.response().noContent();
        HttpHandler timed = Metrics.timed(metrics, "/health", delegate);
        FakeHttpExchange ex = new FakeHttpExchange("/health");
        timed.handle(ex);
        assertTrue(ex.response().noContentCalled);
        assertEquals(1, metrics.counterValue(Metrics.HTTP_REQUESTS, Map.of("route", "/health")));
        assertEquals(1, metrics.timerCount(Metrics.HTTP_REQUEST_DURATION, Map.of("route", "/health")));
    }

    @Test
    void healthBodyIsJacksonSerializable() throws Exception {
        inventory.started("health", "0.1.0");
        registry.register(checkOf("health", State.UP));
        FakeHttpExchange ex = new FakeHttpExchange("/health");
        new HealthHandler(registry, inventory, metrics).handle(ex);
        JsonNode root = mapper.readTree(mapper.writeValueAsString(ex.response().jsonBody));
        assertEquals("UP", root.get("status").asText());
        assertEquals("UP", root.get("liveness").asText());
        assertEquals("UP", root.at("/checks/health/state").asText());
        assertEquals("health", root.at("/plugins/0/id").asText());
    }
}

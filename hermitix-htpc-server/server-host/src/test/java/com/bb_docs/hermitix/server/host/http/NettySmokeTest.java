package com.bb_docs.hermitix.server.host.http;

import com.fasterxml.jackson.databind.JsonNode;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.Test;

import java.net.URI;
import java.net.http.HttpClient;
import java.net.http.HttpRequest;
import java.net.http.HttpResponse;
import java.util.Map;

import static org.junit.jupiter.api.Assertions.*;

/** P0-04 功能点完整流程：真起 Netty、真实 HTTP 往返（信封/traceId/404/405/405→错误信封）。 */
class NettySmokeTest {

    private NettyHttpServer server;
    private final HttpClient client = HttpClient.newHttpClient();

    @BeforeEach
    void setUp() throws Exception {
        RouterImpl router = new RouterImpl();
        router.get("/smoke", ex -> ex.response().json(200, Map.of("hello", "world")));
        router.post("/only-post", ex -> ex.response().json(201, Map.of("created", true)));
        server = new NettyHttpServer(0, router);
        int port = server.start();
        base = "http://127.0.0.1:" + port;
    }

    private String base;

    @AfterEach
    void tearDown() {
        server.stop();
    }

    @Test
    void getReturnsEnvelopeWithTraceId() throws Exception {
        HttpResponse<String> resp = client.send(
                HttpRequest.newBuilder(URI.create(base + "/smoke")).GET().build(),
                HttpResponse.BodyHandlers.ofString());
        assertEquals(200, resp.statusCode());
        assertNotNull(resp.headers().firstValue("x-trace-id").orElse(null));
        JsonNode root = JsonMapper.mapper().readTree(resp.body());
        assertEquals("ok", root.get("code").asText());
        assertEquals("world", root.at("/data/hello").asText());
    }

    @Test
    void routesEndpointExposesRouteIndex() throws Exception {
        RouterImpl r = new RouterImpl();
        r.get("/ping", ex -> ex.response().json(200, "pong"));
        r.post("/submit", ex -> ex.response().json(201, "ok"));
        Map<String, String> index = r.routeIndex();
        assertEquals(2, index.size());
        assertTrue(index.containsKey("GET /ping"));
        assertTrue(index.containsKey("POST /submit"));
    }

    @Test
    void unknownPathReturns404Envelope() throws Exception {
        HttpResponse<String> resp = client.send(
                HttpRequest.newBuilder(URI.create(base + "/missing")).GET().build(),
                HttpResponse.BodyHandlers.ofString());
        assertEquals(404, resp.statusCode());
        JsonNode root = JsonMapper.mapper().readTree(resp.body());
        assertEquals("NOT_FOUND", root.get("code").asText());
    }

    @Test
    void wrongMethodReturns405() throws Exception {
        HttpResponse<String> resp = client.send(
                HttpRequest.newBuilder(URI.create(base + "/only-post")).GET().build(),
                HttpResponse.BodyHandlers.ofString());
        assertEquals(405, resp.statusCode());
        JsonNode root = JsonMapper.mapper().readTree(resp.body());
        assertEquals("METHOD_NOT_ALLOWED", root.get("code").asText());
    }

    @Test
    void traceIdHeaderIsHonored() throws Exception {
        HttpResponse<String> resp = client.send(
                HttpRequest.newBuilder(URI.create(base + "/smoke"))
                        .header("x-trace-id", "caller-trace-1").GET().build(),
                HttpResponse.BodyHandlers.ofString());
        assertEquals("caller-trace-1", resp.headers().firstValue("x-trace-id").orElse(null));
        assertTrue(resp.body().contains("caller-trace-1"), "信封 traceId 应透传调用方 traceId");
    }
}

package com.bb_docs.hermitix.server.host.http;

import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import com.bb_docs.hermitix.server.api.http.HttpHandler;
import com.bb_docs.hermitix.server.api.http.HttpRequest;
import com.bb_docs.hermitix.server.api.http.Middleware;
import com.fasterxml.jackson.databind.JsonNode;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.Test;

import java.util.ArrayList;
import java.util.List;
import java.util.Map;

import static org.junit.jupiter.api.Assertions.*;

class RouterImplTest {

    private RouterImpl router;

    @BeforeEach
    void setUp() {
        router = new RouterImpl();
    }

    private HttpExchangeImpl exchange(String method, String path) {
        return new HttpExchangeImpl(new HttpRequest(method, path, null, Map.of(), Map.of(), new byte[0]),
                Map.of(), "trace-x");
    }

    @Test
    void getRouteReturnsWrappedEnvelope() throws Exception {
        router.get("/ping", ex -> ex.response().json(200, Map.of("pong", true)));
        HttpExchangeImpl ex = exchange("GET", "/ping");
        router.dispatch(ex);
        assertEquals(200, ex.responseImpl().status());
        JsonNode root = JsonMapper.mapper().readTree(ex.responseImpl().bodyText());
        assertEquals("ok", root.get("code").asText());
        assertEquals("trace-x", root.get("traceId").asText());
        assertTrue(root.at("/data/pong").asBoolean());
    }

    @Test
    void unknownPathIs404() {
        HttpExchangeImpl ex = exchange("GET", "/nope");
        ApiException e = assertThrows(ApiException.class, () -> router.dispatch(ex));
        assertEquals(ErrorCode.NOT_FOUND, e.code());
    }

    @Test
    void knownPathWrongMethodIs405() {
        router.post("/submit", ex -> ex.response().noContent());
        HttpExchangeImpl ex = exchange("GET", "/submit");
        ApiException e = assertThrows(ApiException.class, () -> router.dispatch(ex));
        assertEquals(ErrorCode.METHOD_NOT_ALLOWED, e.code());
    }

    @Test
    void pathVarsBound() throws Exception {
        router.get("/api/media/{id}/play", ex -> ex.response().json(200, ex.request().pathVar("id")));
        HttpExchangeImpl ex = exchange("GET", "/api/media/42/play");
        router.dispatch(ex);
        JsonNode root = JsonMapper.mapper().readTree(ex.responseImpl().bodyText());
        assertEquals("42", root.at("/data").asText());
    }

    @Test
    void middlewareOnionOrder() throws Exception {
        List<String> order = new ArrayList<>();
        router.use((ex, chain) -> {
            order.add("m1-before");
            chain.proceed(ex);
            order.add("m1-after");
        });
        router.use((ex, chain) -> {
            order.add("m2-before");
            chain.proceed(ex);
            order.add("m2-after");
        });
        router.get("/m", ex -> {
            order.add("handler");
            ex.response().json(200, "ok");
        });
        HttpExchangeImpl ex = exchange("GET", "/m");
        router.dispatch(ex);
        assertEquals(List.of("m2-before", "m1-before", "handler", "m1-after", "m2-after"), order);
    }

    @Test
    void routeMiddlewareOnionOrderMatchesGlobalChain() throws Exception {
        List<String> order = new ArrayList<>();
        Middleware m1 = (ex, chain) -> {
            order.add("m1-before");
            chain.proceed(ex);
            order.add("m1-after");
        };
        Middleware m2 = (ex, chain) -> {
            order.add("m2-before");
            chain.proceed(ex);
            order.add("m2-after");
        };
        HttpHandler handler = ex -> {
            order.add("handler");
            ex.response().noContent();
        };
        RouterImpl.Route route = new RouterImpl.Route(
                "test", "GET", "/m", handler, null, List.of(m1, m2));

        RouterImpl.runRouteMiddlewares(route, exchange("GET", "/m"));
        assertEquals(List.of("m2-before", "m1-before", "handler", "m1-after", "m2-after"), order);
    }

    @Test
    void apiExceptionPropagatesWithStatus() {
        router.get("/forbidden", ex -> {
            throw ApiException.forbidden("no permission");
        });
        HttpExchangeImpl ex = exchange("GET", "/forbidden");
        ApiException e = assertThrows(ApiException.class, () -> router.dispatch(ex));
        assertEquals(403, e.httpStatus());
    }

    @Test
    void routeIndexForContractChecks() {
        router.get("/healthz", ex -> ex.response().json(200, "up"));
        router.post("/api/auth/login", ex -> ex.response().json(200, "ok"));
        Map<String, String> index = router.routeIndex();
        assertEquals(2, index.size());
        assertTrue(index.containsKey("GET /healthz"));
        assertTrue(index.containsKey("POST /api/auth/login"));
    }
}

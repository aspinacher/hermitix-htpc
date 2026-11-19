package com.bb_docs.hermitix.server.http;

import static org.junit.jupiter.api.Assertions.*;
import org.junit.jupiter.api.Test;

class RouterTest {
    private Ctx ctxOf(String method, String uri) {
        var req = new io.netty.handler.codec.http.DefaultFullHttpRequest(
                io.netty.handler.codec.http.HttpVersion.HTTP_1_1,
                io.netty.handler.codec.http.HttpMethod.valueOf(method), uri);
        return new Ctx(req, "");
    }

    @Test
    void matchesStaticPath() throws Exception {
        Router router = new Router();
        boolean[] hit = {false};
        router.get("/healthz", c -> hit[0] = true);
        assertTrue(router.handle(ctxOf("GET", "/healthz")));
        assertTrue(hit[0]);
    }

    @Test
    void extractsPathParams() throws Exception {
        Router router = new Router();
        String[] got = {null};
        router.get("/api/steam/appdetails/{appid}", c -> got[0] = c.param("appid"));
        router.handle(ctxOf("GET", "/api/steam/appdetails/620"));
        assertEquals("620", got[0]);
    }

    @Test
    void unknownPathReturnsFalse() throws Exception {
        Router router = new Router();
        router.get("/healthz", c -> {});
        assertFalse(router.handle(ctxOf("GET", "/nope")));
    }

    @Test
    void methodMismatchReturnsFalse() throws Exception {
        Router router = new Router();
        router.get("/api/devices", c -> {});
        assertFalse(router.handle(ctxOf("POST", "/api/devices")));
    }

    @Test
    void middlewareRunsInOrder() throws Exception {
        Router router = new Router();
        StringBuilder order = new StringBuilder();
        router.use((c, next) -> { order.append('A'); next.run(); });
        router.get("/x", java.util.List.of((c, next) -> { order.append('B'); next.run(); }),
                c -> order.append('C'));
        router.handle(ctxOf("GET", "/x"));
        assertEquals("ABC", order.toString());
    }

    @Test
    void queryParametersParsed() {
        Ctx c = ctxOf("GET", "/api/sync/pull?cursor=42&limit=7");
        assertEquals("42", c.query("cursor", "0"));
        assertEquals("7", c.query("limit", "100"));
        assertEquals("0", c.query("missing", "0"));
    }
}
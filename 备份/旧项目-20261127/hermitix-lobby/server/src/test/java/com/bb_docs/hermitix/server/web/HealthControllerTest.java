package com.bb_docs.hermitix.server.web;

import static org.junit.jupiter.api.Assertions.*;
import com.bb_docs.hermitix.server.http.Ctx;
import org.junit.jupiter.api.Test;

class HealthControllerTest {

    @Test
    void metaVersionReturnsServiceAndVersion() {
        Ctx ctx = ctxOf("GET", "/api/meta/version");
        try {
            HealthController.metaVersion(ctx);
            fail("expected ResponseSignal");
        } catch (Ctx.ResponseSignal sig) {
            assertEquals(200, sig.status);
            assertTrue(sig.payload.contains("\"version\":\"" + HealthController.VERSION + "\""));
            assertTrue(sig.payload.contains("hermitix-lobby-server"));
        }
    }

    private Ctx ctxOf(String method, String uri) {
        var req = new io.netty.handler.codec.http.DefaultFullHttpRequest(
                io.netty.handler.codec.http.HttpVersion.HTTP_1_1,
                io.netty.handler.codec.http.HttpMethod.valueOf(method), uri);
        return new Ctx(req, "");
    }
}
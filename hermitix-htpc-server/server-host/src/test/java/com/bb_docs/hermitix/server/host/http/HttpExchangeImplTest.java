package com.bb_docs.hermitix.server.host.http;

import com.bb_docs.hermitix.server.api.http.Envelope;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import com.bb_docs.hermitix.server.api.http.HttpRequest;
import com.fasterxml.jackson.databind.JsonNode;
import org.junit.jupiter.api.Test;

import java.nio.charset.StandardCharsets;
import java.util.Map;

import static org.junit.jupiter.api.Assertions.*;

class HttpExchangeImplTest {

    private HttpExchangeImpl exchange(String traceId) {
        return new HttpExchangeImpl(new HttpRequest("GET", "/api/x", null, Map.of(), Map.of(), new byte[0]),
                Map.of(), traceId);
    }

    @Test
    void jsonWrapsDataInEnvelope() throws Exception {
        HttpExchangeImpl ex = exchange("t-1");
        ex.response().json(200, Map.of("k", "v"));
        assertEquals(200, ex.responseImpl().status());
        JsonNode root = JsonMapper.mapper().readTree(ex.responseImpl().bodyText());
        assertEquals("ok", root.get("code").asText());
        assertEquals("t-1", root.get("traceId").asText());
        assertEquals("v", root.at("/data/k").asText());
    }

    @Test
    void envelopePassthrough() throws Exception {
        HttpExchangeImpl ex = exchange("t-2");
        Envelope direct = Envelope.error(ErrorCode.CONFLICT, "dup", "t-2");
        ex.response().json(409, direct);
        JsonNode root = JsonMapper.mapper().readTree(ex.responseImpl().bodyText());
        assertEquals("CONFLICT", root.get("code").asText());
        assertFalse(root.has("data"));
    }

    @Test
    void rawContentPassedThrough() {
        HttpExchangeImpl ex = exchange("t-3");
        ex.response().raw(206, "application/octet-stream", new byte[]{1, 2, 3});
        assertEquals(206, ex.responseImpl().status());
        assertArrayEquals(new byte[]{1, 2, 3}, ex.responseImpl().body());
    }

    @Test
    void noContentSets204() {
        HttpExchangeImpl ex = exchange("t-4");
        ex.response().noContent();
        assertEquals(204, ex.responseImpl().status());
        assertTrue(ex.responseImpl().isNoContent());
    }

    @Test
    void pathVarsBinding() {
        HttpExchangeImpl ex = exchange("t-5");
        HttpExchangeImpl bound = (HttpExchangeImpl) ex.withPathVars(Map.of("id", "9"));
        assertEquals("9", bound.request().pathVar("id"));
        assertNull(ex.request().pathVar("id"), "原 exchange 不受影响");
    }

    @Test
    void attrsCarryValues() {
        HttpExchangeImpl ex = exchange("t-6");
        ex.attr("principal", "user-1");
        assertEquals("user-1", ex.attr("principal", String.class));
    }

    @Test
    void bodyTextUtf8() {
        byte[] raw = "中文".getBytes(StandardCharsets.UTF_8);
        HttpExchangeImpl ex = new HttpExchangeImpl(new HttpRequest("POST", "/p", null, Map.of(), Map.of(), raw),
                Map.of(), "t-7");
        assertEquals("中文", ex.request().bodyText());
    }
}

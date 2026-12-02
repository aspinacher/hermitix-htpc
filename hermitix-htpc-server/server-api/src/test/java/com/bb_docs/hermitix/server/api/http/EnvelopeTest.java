package com.bb_docs.hermitix.server.api.http;

import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;
import com.fasterxml.jackson.datatype.jsr310.JavaTimeModule;
import org.junit.jupiter.api.Test;

import java.util.Map;

import static org.junit.jupiter.api.Assertions.*;

class EnvelopeTest {

    private final ObjectMapper mapper = new ObjectMapper().registerModule(new JavaTimeModule());

    @Test
    void okEnvelopeRoundTrip() throws Exception {
        Envelope env = Envelope.ok(Map.of("id", "u1"), "trace-1");
        JsonNode root = mapper.readTree(mapper.writeValueAsString(env));
        assertEquals("ok", root.get("code").asText());
        assertEquals("trace-1", root.get("traceId").asText());
        assertEquals("u1", root.at("/data/id").asText());
    }

    @Test
    void errorEnvelopeOmitsNullFields() throws Exception {
        Envelope env = Envelope.error(ErrorCode.UNAUTHORIZED, "missing token", "trace-2");
        JsonNode root = mapper.readTree(mapper.writeValueAsString(env));
        assertFalse(root.has("data"));
        assertEquals("UNAUTHORIZED", root.get("code").asText());
        assertEquals("missing token", root.get("message").asText());
    }

    @Test
    void errorCodeMapsToHttpStatus() {
        assertEquals(401, ErrorCode.UNAUTHORIZED.status());
        assertEquals(404, ErrorCode.NOT_FOUND.status());
        assertEquals(422, ErrorCode.VALIDATION.status());
        assertEquals(413, ErrorCode.PAYLOAD_TOO_LARGE.status());
        assertEquals(429, ErrorCode.RATE_LIMITED.status());
    }

    @Test
    void apiExceptionCarriesCodeAndStatus() {
        ApiException ex = ApiException.forbidden("no permission");
        assertEquals(ErrorCode.FORBIDDEN, ex.code());
        assertEquals(403, ex.httpStatus());
    }
}

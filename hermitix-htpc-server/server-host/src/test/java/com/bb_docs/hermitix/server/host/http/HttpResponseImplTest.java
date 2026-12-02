package com.bb_docs.hermitix.server.host.http;

import com.bb_docs.hermitix.server.api.http.BodyReads;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;
import org.junit.jupiter.api.Test;

import java.nio.charset.StandardCharsets;
import java.util.LinkedHashMap;
import java.util.Map;

import static org.junit.jupiter.api.Assertions.*;

/** HttpResponseImpl.raw 出口兜底回归（07 §3.4 P1-4）：超限改判 413 信封，不污染附带头。 */
class HttpResponseImplTest {

    private final ObjectMapper mapper = new ObjectMapper();

    @Test
    void rawUnderLimitPassesThrough() {
        HttpResponseImpl resp = new HttpResponseImpl("trace-1");
        byte[] body = "hello".getBytes(StandardCharsets.UTF_8);
        resp.raw(200, "text/plain; charset=utf-8", body);
        assertEquals(200, resp.status());
        assertEquals("text/plain; charset=utf-8", resp.contentType());
        assertArrayEquals(body, resp.body());
    }

    /** 恰达上限放行（边界不得误杀）。 */
    @Test
    void rawExactlyAtLimitPassesThrough() {
        HttpResponseImpl resp = new HttpResponseImpl("trace-1");
        resp.raw(200, "application/octet-stream", new byte[(int) BodyReads.MAX_RAW_BYTES]);
        assertEquals(200, resp.status());
        assertEquals(BodyReads.MAX_RAW_BYTES, resp.body().length);
    }

    /** 超 1 字节即改判：413 + JSON 信封 + code=PAYLOAD_TOO_LARGE。 */
    @Test
    void rawOverLimitRejectedWithEnvelope() throws Exception {
        HttpResponseImpl resp = new HttpResponseImpl("trace-2");
        resp.raw(200, "application/octet-stream", new byte[(int) BodyReads.MAX_RAW_BYTES + 1]);
        assertEquals(413, resp.status());
        assertEquals("application/json; charset=utf-8", resp.contentType());
        JsonNode root = mapper.readTree(resp.body());
        assertEquals(ErrorCode.PAYLOAD_TOO_LARGE.name(), root.get("code").asText());
        assertTrue(root.get("message").asText().contains("大小上限"));
        assertEquals("trace-2", root.get("traceId").asText());
        assertTrue(resp.body().length < 1024, "413 信封本身必须小巧，不得再放大响应");
    }

    /** 4 参重载超限：原请求的 Content-Length 等头不得覆盖到 413 信封上（对账护栏）。 */
    @Test
    void rawOverLimitDropsExtraHeaders() {
        HttpResponseImpl resp = new HttpResponseImpl("trace-3");
        Map<String, String> extra = new LinkedHashMap<>();
        extra.put("Content-Length", String.valueOf(BodyReads.MAX_RAW_BYTES + 999));
        extra.put("Content-Range", "bytes 0-1/999999");
        resp.raw(200, "application/octet-stream",
                new byte[(int) BodyReads.MAX_RAW_BYTES + 1], extra);
        assertEquals(413, resp.status());
        assertNull(resp.headers().get("Content-Length"));
        assertNull(resp.headers().get("Content-Range"));
    }

    /** 4 参重载正常路径：附带头原样透传（不得被兜底逻辑误伤）。 */
    @Test
    void rawFourArgUnderLimitKeepsExtraHeaders() {
        HttpResponseImpl resp = new HttpResponseImpl("trace-4");
        Map<String, String> extra = new LinkedHashMap<>();
        extra.put("Content-Range", "bytes 0-3/999999");
        resp.raw(206, "video/mp2t", new byte[]{1, 2, 3, 4}, extra);
        assertEquals(206, resp.status());
        assertEquals("bytes 0-3/999999", resp.headers().get("Content-Range"));
    }

    @Test
    void noContentStillWorksAfterOversizedRejection() {
        HttpResponseImpl resp = new HttpResponseImpl("trace-5");
        resp.raw(200, "application/octet-stream", new byte[(int) BodyReads.MAX_RAW_BYTES + 1]);
        assertEquals(413, resp.status());
        resp.noContent();
        assertEquals(204, resp.status());
        assertTrue(resp.isNoContent());
    }
}
package com.bb_docs.hermitix.storage.fm;

import com.bb_docs.hermitix.server.api.http.HttpExchange;
import com.bb_docs.hermitix.server.api.http.HttpRequest;
import com.bb_docs.hermitix.server.api.http.HttpResponse;

import java.nio.charset.StandardCharsets;
import java.util.LinkedHashMap;
import java.util.Map;

/**
 * Test HttpExchange carrying query/body and capturing the response (withPathVars rebinds in place,
 * same convention as MediaTestExchange).
 */
final class FmTestExchange implements HttpExchange {

    private final String method;
    private final String path;
    private final String query;
    private final byte[] body;
    private final Map<String, Object> attrs = new LinkedHashMap<>();
    private final Captured captured = new Captured();
    private Map<String, String> pathVars;

    FmTestExchange(String method, String path, String query, String bodyJson) {
        this(method, path, null, query, bodyJson);
    }

    FmTestExchange(String method, String path, Map<String, String> pathVars, String query, String bodyJson) {
        this.method = method;
        this.path = path;
        this.pathVars = pathVars == null ? new LinkedHashMap<>() : new LinkedHashMap<>(pathVars);
        this.query = query == null ? "" : query;
        this.body = bodyJson == null ? new byte[0] : bodyJson.getBytes(StandardCharsets.UTF_8);
    }

    @Override
    public HttpRequest request() {
        Map<String, String> headers = new LinkedHashMap<>();
        headers.put("Content-Type", "application/json");
        return new HttpRequest(method, path, query, headers, pathVars, body);
    }

    @Override
    public HttpResponse response() {
        return captured;
    }

    @Override
    @SuppressWarnings("unchecked")
    public <T> T attr(String key, Class<T> type) {
        return (T) attrs.get(key);
    }

    @Override
    public void attr(String key, Object value) {
        attrs.put(key, value);
    }

    @Override
    public String traceId() {
        return "fm-test";
    }

    @Override
    public HttpExchange withPathVars(Map<String, String> newVars) {
        this.pathVars = new LinkedHashMap<>(newVars);
        return this;
    }

    Captured captured() {
        return captured;
    }

    /** Captured response holder. */
    static final class Captured implements HttpResponse {

        private static final com.fasterxml.jackson.databind.ObjectMapper JSON =
                new com.fasterxml.jackson.databind.ObjectMapper();

        private int status;
        private String contentType;
        private byte[] body;
        // 2026-12-19 文件管理域批（追加式）：raw 附加头捕获（Content-Disposition 断言用；既有测试零影响）
        private Map<String, String> extraHeaders;

        @Override
        public void json(int status, Object body) {
            this.status = status;
            this.contentType = "application/json; charset=utf-8";
            if (body instanceof byte[] bytes) {
                this.body = bytes;
                return;
            }
            try {
                this.body = JSON.writeValueAsBytes(body);
            } catch (Exception failure) {
                throw new IllegalStateException("failed to serialize test response", failure);
            }
        }

        @Override
        public void raw(int status, String contentType, byte[] body) {
            this.status = status;
            this.contentType = contentType;
            this.body = body;
        }

        @Override
        public void noContent() {
            this.status = 204;
            this.contentType = null;
            this.body = null;
        }

        @Override
        public void raw(int status, String contentType, byte[] body, Map<String, String> extraHeaders) {
            this.extraHeaders = extraHeaders;
            raw(status, contentType, body);
        }

        Map<String, String> extraHeaders() {
            return extraHeaders;
        }

        int status() {
            return status;
        }

        String contentType() {
            return contentType;
        }

        byte[] bodyBytes() {
            return body;
        }

        String bodyText() {
            return body == null ? null : new String(body, StandardCharsets.UTF_8);
        }
    }
}

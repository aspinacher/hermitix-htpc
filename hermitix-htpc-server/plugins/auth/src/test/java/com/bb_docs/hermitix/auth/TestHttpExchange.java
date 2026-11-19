package com.bb_docs.hermitix.auth;

import com.bb_docs.hermitix.server.api.http.HttpExchange;
import com.bb_docs.hermitix.server.api.http.HttpRequest;
import com.bb_docs.hermitix.server.api.http.HttpResponse;

import java.nio.charset.StandardCharsets;
import java.util.LinkedHashMap;
import java.util.Map;

/** 测试用 HttpExchange：请求可构造，响应落 captured 字段。 */
final class TestHttpExchange implements HttpExchange {

    private final HttpRequest request;
    private final CapturedResponse captured = new CapturedResponse();

    TestHttpExchange(String method, String path, Map<String, String> headers, byte[] body) {
        this(method, path, headers, body, Map.of());
    }

    TestHttpExchange(String method, String path, Map<String, String> headers, byte[] body,
                     Map<String, String> pathVars) {
        this.request = new HttpRequest(method, path, "", headers, pathVars, body);
    }

    static TestHttpExchange json(String method, String path, String bodyJson, Map<String, String> pathVars) {
        Map<String, String> headers = new LinkedHashMap<>();
        headers.put("Content-Type", "application/json");
        byte[] body = bodyJson == null ? new byte[0] : bodyJson.getBytes(StandardCharsets.UTF_8);
        return new TestHttpExchange(method, path, headers, body, pathVars);
    }

    @Override
    public HttpRequest request() {
        return request;
    }

    @Override
    public HttpResponse response() {
        return captured;
    }

    @Override
    public <T> T attr(String key, Class<T> type) {
        return null;
    }

    @Override
    public void attr(String key, Object value) {
    }

    @Override
    public String traceId() {
        return "test-trace";
    }

    @Override
    public HttpExchange withPathVars(Map<String, String> pathVars) {
        return new TestHttpExchange(request.method(), request.path(), request.headers(), request.body(), pathVars);
    }

    CapturedResponse captured() {
        return captured;
    }

    static final class CapturedResponse implements HttpResponse {

        private int status;
        private Object body;
        private boolean noContent;

        @Override
        public void json(int status, Object body) {
            this.status = status;
            this.body = body;
        }

        @Override
        public void raw(int status, String contentType, byte[] body) {
            this.status = status;
            this.body = new String(body, StandardCharsets.UTF_8);
        }

        @Override
        public void noContent() {
            this.noContent = true;
            this.status = 204;
        }

        int status() {
            return status;
        }

        Object body() {
            return body;
        }

        boolean isNoContent() {
            return noContent;
        }

        @SuppressWarnings("unchecked")
        <T> T body(Class<T> type) {
            return (T) body;
        }
    }
}

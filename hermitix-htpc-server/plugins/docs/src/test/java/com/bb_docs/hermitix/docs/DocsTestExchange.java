package com.bb_docs.hermitix.docs;

import com.bb_docs.hermitix.server.api.http.HttpExchange;
import com.bb_docs.hermitix.server.api.http.HttpRequest;
import com.bb_docs.hermitix.server.api.http.HttpResponse;

import java.nio.charset.StandardCharsets;
import java.util.LinkedHashMap;
import java.util.Map;

/** 测试 HttpExchange：携带 pathVars/Principal，捕获端点响应（形态对齐 VisionTestExchange）。 */
final class DocsTestExchange implements HttpExchange {

    private final HttpRequest request;
    private final CapturedResponse captured = new CapturedResponse();
    private final Map<String, Object> attrs = new LinkedHashMap<>();

    DocsTestExchange(String method, String path, Map<String, String> pathVars, String bodyJson) {
        this(method, path, "", pathVars, bodyJson);
    }

    DocsTestExchange(String method, String path, String query, Map<String, String> pathVars, String bodyJson) {
        Map<String, String> headers = new LinkedHashMap<>();
        headers.put("Content-Type", "application/json");
        byte[] body = bodyJson == null ? new byte[0] : bodyJson.getBytes(StandardCharsets.UTF_8);
        this.request = new HttpRequest(method, path, query == null ? "" : query, headers, pathVars, body);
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
        return "docs-off-p1-test";
    }

    @Override
    public HttpExchange withPathVars(Map<String, String> pathVars) {
        DocsTestExchange copy = new DocsTestExchange(request.method(), request.path(),
                request.query(), pathVars, request.bodyText());
        copy.attrs.putAll(attrs);
        return copy;
    }

    static final class CapturedResponse implements HttpResponse {

        private int status;
        private Object body;

        @Override
        public void json(int status, Object body) {
            this.status = status;
            this.body = body;
        }

        @Override
        public void raw(int status, String contentType, byte[] body) {
            this.status = status;
            this.body = body;
        }

        @Override
        public void noContent() {
            this.status = 204;
            this.body = null;
        }

        int status() {
            return status;
        }

        Object body() {
            return body;
        }
    }
}

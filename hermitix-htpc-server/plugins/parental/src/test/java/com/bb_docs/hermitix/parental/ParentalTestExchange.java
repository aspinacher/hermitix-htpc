package com.bb_docs.hermitix.parental;

import com.bb_docs.hermitix.server.api.http.HttpExchange;
import com.bb_docs.hermitix.server.api.http.HttpRequest;
import com.bb_docs.hermitix.server.api.http.HttpResponse;

import java.nio.charset.StandardCharsets;
import java.util.LinkedHashMap;
import java.util.Map;

/**
 * 测试 HttpExchange：携带 pathVars/query/请求体/Principal attr，捕获端点响应（notification 同款夹具，
 * 增请求体——B2 端点有 JSON body）。
 */
final class ParentalTestExchange implements HttpExchange {

    private final HttpRequest request;
    private final CapturedResponse captured = new CapturedResponse();
    private final Map<String, Object> attrs = new LinkedHashMap<>();

    ParentalTestExchange(String method, String path, String query, Map<String, String> pathVars) {
        this(method, path, query, pathVars, null);
    }

    ParentalTestExchange(String method, String path, String query, Map<String, String> pathVars, String body) {
        Map<String, String> headers = new LinkedHashMap<>();
        headers.put("Content-Type", "application/json");
        byte[] raw = body == null ? new byte[0] : body.getBytes(StandardCharsets.UTF_8);
        this.request = new HttpRequest(method, path, query == null ? "" : query, headers, pathVars, raw);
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
        return "parental-test";
    }

    @Override
    public HttpExchange withPathVars(Map<String, String> pathVars) {
        ParentalTestExchange copy = new ParentalTestExchange(request.method(), request.path(), request.query(),
                pathVars, request.bodyText());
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

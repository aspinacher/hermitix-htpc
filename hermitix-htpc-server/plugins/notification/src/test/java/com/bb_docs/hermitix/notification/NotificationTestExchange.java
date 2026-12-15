package com.bb_docs.hermitix.notification;

import com.bb_docs.hermitix.server.api.http.HttpExchange;
import com.bb_docs.hermitix.server.api.http.HttpRequest;
import com.bb_docs.hermitix.server.api.http.HttpResponse;

import java.nio.charset.StandardCharsets;
import java.util.LinkedHashMap;
import java.util.Map;

/** 测试 HttpExchange：携带 pathVars/query/Principal attr，捕获端点响应（vision 同款夹具）。 */
final class NotificationTestExchange implements HttpExchange {

    private final HttpRequest request;
    private final CapturedResponse captured = new CapturedResponse();
    private final Map<String, Object> attrs = new LinkedHashMap<>();

    NotificationTestExchange(String method, String path, String query, Map<String, String> pathVars) {
        Map<String, String> headers = new LinkedHashMap<>();
        headers.put("Content-Type", "application/json");
        byte[] body = new byte[0];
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
        return "notification-test";
    }

    @Override
    public HttpExchange withPathVars(Map<String, String> pathVars) {
        NotificationTestExchange copy = new NotificationTestExchange(request.method(), request.path(), request.query(), pathVars);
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

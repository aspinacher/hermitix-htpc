package com.bb_docs.hermitix.lobby;

import com.bb_docs.hermitix.server.api.http.HttpExchange;
import com.bb_docs.hermitix.server.api.http.HttpRequest;
import com.bb_docs.hermitix.server.api.http.HttpResponse;

import java.nio.charset.StandardCharsets;
import java.util.LinkedHashMap;
import java.util.Map;

/** 测试 HttpExchange（模式同 book BookTestExchange）：携带 pathVars/query/Principal，捕获响应；支持 raw 字节体。 */
final class LobbyTestExchange implements HttpExchange {

    private final HttpRequest request;
    private final CapturedResponse captured = new CapturedResponse();
    private final Map<String, Object> attrs = new LinkedHashMap<>();

    LobbyTestExchange(String method, String path, Map<String, String> pathVars, String query, String bodyJson) {
        this(method, path, pathVars, query, bodyJson == null ? new byte[0] : bodyJson.getBytes(StandardCharsets.UTF_8));
    }

    LobbyTestExchange(String method, String path, Map<String, String> pathVars, String query, byte[] body) {
        Map<String, String> headers = new LinkedHashMap<>();
        headers.put("Content-Type", "application/json");
        this.request = new HttpRequest(method, path, query == null ? "" : query, headers, pathVars, body);
    }

    @Override public HttpRequest request() { return request; }
    @Override public HttpResponse response() { return captured; }
    @Override public <T> T attr(String key, Class<T> type) { return (T) attrs.get(key); }
    @Override public void attr(String key, Object value) { attrs.put(key, value); }
    @Override public String traceId() { return "lobby-endpoint-test"; }
    @Override public HttpExchange withPathVars(Map<String, String> pathVars) {
        LobbyTestExchange copy = new LobbyTestExchange(request.method(), request.path(), pathVars, request.query(), request.body());
        copy.attrs.putAll(attrs);
        return copy;
    }

    static final class CapturedResponse implements HttpResponse {
        private int status;
        private Object body;

        @Override public void json(int status, Object body) { this.status = status; this.body = body; }
        @Override public void raw(int status, String contentType, byte[] body) { this.status = status; this.body = body; }
        @Override public void noContent() { this.status = 204; this.body = null; }

        int status() { return status; }
        Object body() { return body; }
    }
}

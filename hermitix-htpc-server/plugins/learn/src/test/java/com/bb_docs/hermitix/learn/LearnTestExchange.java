package com.bb_docs.hermitix.learn;

import com.bb_docs.hermitix.server.api.http.HttpExchange;
import com.bb_docs.hermitix.server.api.http.HttpRequest;
import com.bb_docs.hermitix.server.api.http.HttpResponse;

import java.nio.charset.StandardCharsets;
import java.util.LinkedHashMap;
import java.util.Map;

/** 测试用 HttpExchange：pathVars/attr 可构造，响应落 captured 字段。 */
final class LearnTestExchange implements HttpExchange {

    private final HttpRequest request;
    // 非 final：withPathVars 产生的绑定副本与原件共享同一响应捕获（宿主语义：响应落连接，
    // 与哪份 pathVars 副本处理无关）——路由顺序 dispatch 测试需要读原件 captured()。
    private CapturedResponse captured = new CapturedResponse();
    private final Map<String, Object> attrs = new LinkedHashMap<>();

    LearnTestExchange(String method, String path, Map<String, String> pathVars, String bodyJson) {
        this(method, path, "", pathVars, bodyJson);
    }

    /** 带查询串（LRN-17 取消共享 ?userId= 等）。 */
    LearnTestExchange(String method, String path, String query, Map<String, String> pathVars, String bodyJson) {
        this(method, path, query, pathVars, defaultHeaders(), bodyJson);
    }

    private LearnTestExchange(String method, String path, String query, Map<String, String> pathVars,
                              Map<String, String> headers, String bodyJson) {
        byte[] body = bodyJson == null ? new byte[0] : bodyJson.getBytes(StandardCharsets.UTF_8);
        this.request = new HttpRequest(method, path, query, headers, pathVars, body);
    }

    private static Map<String, String> defaultHeaders() {
        Map<String, String> headers = new LinkedHashMap<>();
        headers.put("Content-Type", "application/json");
        return headers;
    }

    /** 复制并追加请求头（LRN-16 X-Space-Unlock 等）；attrs 与 withPathVars 同规则复制。 */
    LearnTestExchange withHeader(String name, String value) {
        Map<String, String> headers = new LinkedHashMap<>(request.headers());
        headers.put(name, value);
        LearnTestExchange copy = new LearnTestExchange(request.method(), request.path(), request.query(),
                request.pathVars(), headers, request.bodyText());
        copy.attrs.putAll(attrs);
        return copy;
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
        return "learn-g16-test";
    }

    @Override
    public HttpExchange withPathVars(Map<String, String> pathVars) {
        LearnTestExchange copy = new LearnTestExchange(request.method(), request.path(), request.query(),
                pathVars, request.bodyText());
        copy.captured = this.captured;
        copy.attrs.putAll(attrs);
        return copy;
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

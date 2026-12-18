package com.bb_docs.hermitix.book;

import com.bb_docs.hermitix.server.api.http.HttpExchange;
import com.bb_docs.hermitix.server.api.http.HttpRequest;
import com.bb_docs.hermitix.server.api.http.HttpResponse;

import java.nio.charset.StandardCharsets;
import java.util.LinkedHashMap;
import java.util.Map;

/** 测试 HttpExchange：携带 pathVars/query/Principal，捕获端点响应。 */
final class BookTestExchange implements HttpExchange {

    private final HttpRequest request;
    private final CapturedResponse captured = new CapturedResponse();
    private final Map<String, Object> attrs = new LinkedHashMap<>();

    BookTestExchange(String method, String path, Map<String, String> pathVars, String query, String bodyJson) {
        this(method, path, pathVars, query, bodyJson, Map.of());
    }

    /** 第292轮：自定义头（Authorization Bearer 等场景；MusicTestExchange 第264轮升级同例）。 */
    BookTestExchange(String method, String path, Map<String, String> pathVars, String query, String bodyJson,
                     Map<String, String> extraHeaders) {
        Map<String, String> headers = new LinkedHashMap<>();
        headers.put("Content-Type", "application/json");
        if (extraHeaders != null) {
            headers.putAll(extraHeaders);
        }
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
        return "book-ownership-test";
    }

    @Override
    public HttpExchange withPathVars(Map<String, String> pathVars) {
        BookTestExchange copy = new BookTestExchange(request.method(), request.path(), pathVars,
                request.query(), request.bodyText());
        copy.attrs.putAll(attrs);
        return copy;
    }

    static final class CapturedResponse implements HttpResponse {

        private int status;
        private Object body;
        private String contentType;

        @Override
        public void json(int status, Object body) {
            this.status = status;
            this.body = body;
        }

        @Override
        public void raw(int status, String contentType, byte[] body) {
            this.status = status;
            this.contentType = contentType; // 第292轮：content-type 捕获（/content 200 断言用）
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

        String contentType() {
            return contentType;
        }
    }
}

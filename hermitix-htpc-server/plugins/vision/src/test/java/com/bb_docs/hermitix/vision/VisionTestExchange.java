package com.bb_docs.hermitix.vision;

import com.bb_docs.hermitix.server.api.http.HttpExchange;
import com.bb_docs.hermitix.server.api.http.HttpRequest;
import com.bb_docs.hermitix.server.api.http.HttpResponse;

import java.nio.charset.StandardCharsets;
import java.util.LinkedHashMap;
import java.util.Map;

/** 测试 HttpExchange：携带 pathVars/Principal，捕获端点响应。 */
final class VisionTestExchange implements HttpExchange {

    private final HttpRequest request;
    private final CapturedResponse captured = new CapturedResponse();
    private final Map<String, Object> attrs = new LinkedHashMap<>();

    VisionTestExchange(String method, String path, Map<String, String> pathVars, String bodyJson) {
        this(method, path, pathVars, bodyJson, Map.of());
    }

    /** VIS-35 批：带 query 串（回收站列表分页/时间线筛选的测试注入；HttpRequest.query 独立于 path）。 */
    VisionTestExchange(String method, String path, String query, Map<String, String> pathVars, String bodyJson) {
        this(method, path, query, pathVars, bodyJson, Map.of());
    }

    private VisionTestExchange(String method, String path, String query, Map<String, String> pathVars,
                               String bodyJson, Map<String, String> extraHeaders) {
        Map<String, String> headers = new LinkedHashMap<>();
        headers.put("Content-Type", "application/json");
        if (extraHeaders != null) {
            headers.putAll(extraHeaders);
        }
        byte[] body = bodyJson == null ? new byte[0] : bodyJson.getBytes(StandardCharsets.UTF_8);
        this.request = new HttpRequest(method, path, query == null ? "" : query, headers, pathVars, body);
    }

    /** 第294轮·绑定路由批：原始字节体（二进制图片上传的测试注入；字符串体会损坏 PNG 字节）。 */
    VisionTestExchange(String method, String path, String query, Map<String, String> pathVars, byte[] body) {
        Map<String, String> headers = new LinkedHashMap<>();
        headers.put("Content-Type", "application/octet-stream");
        this.request = new HttpRequest(method, path, query == null ? "" : query, headers, pathVars,
                body == null ? new byte[0] : body);
    }

    /** 第238轮：带自定义请求头（解锁令牌 X-Album-Unlock 的测试注入）。 */
    VisionTestExchange(String method, String path, Map<String, String> pathVars, String bodyJson, Map<String, String> extraHeaders) {
        Map<String, String> headers = new LinkedHashMap<>();
        headers.put("Content-Type", "application/json");
        if (extraHeaders != null) {
            headers.putAll(extraHeaders);
        }
        byte[] body = bodyJson == null ? new byte[0] : bodyJson.getBytes(StandardCharsets.UTF_8);
        this.request = new HttpRequest(method, path, "", headers, pathVars, body);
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
        return "vision-ownership-test";
    }

    @Override
    public HttpExchange withPathVars(Map<String, String> pathVars) {
        VisionTestExchange copy = new VisionTestExchange(request.method(), request.path(), pathVars, request.bodyText());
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

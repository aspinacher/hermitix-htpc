package com.bb_docs.hermitix.media;

import com.bb_docs.hermitix.media.service.AuthFlow;
import com.bb_docs.hermitix.server.api.http.HttpExchange;
import com.bb_docs.hermitix.server.api.http.HttpRequest;
import com.bb_docs.hermitix.server.api.http.HttpResponse;
import com.bb_docs.hermitix.server.api.security.Principal;

import java.nio.charset.StandardCharsets;
import java.util.LinkedHashMap;
import java.util.Map;

/**
 * 测试 HttpExchange：携带 pathVars/query/Principal（attr 预置，模拟 guard 后的已认证请求），捕获端点响应。
 *
 * <p>与宿主差异：withPathVars 就地重绑并返回自身（响应捕获留在同一实例；宿主是复制新 exchange，
 * 测试替身无需复制语义）。
 */
final class MediaTestExchange implements HttpExchange {

    private final String method;
    private final String path;
    private final String query;
    private final byte[] body;
    private final Map<String, Object> attrs = new LinkedHashMap<>();
    private final CapturedResponse captured = new CapturedResponse();
    private Map<String, String> pathVars;

    MediaTestExchange(String method, String path, Map<String, String> pathVars, String query, String bodyJson) {
        this.method = method;
        this.path = path;
        this.pathVars = pathVars == null ? new LinkedHashMap<>() : new LinkedHashMap<>(pathVars);
        this.query = query == null ? "" : query;
        this.body = bodyJson == null ? new byte[0] : bodyJson.getBytes(StandardCharsets.UTF_8);
    }

    /** 预置 Principal（模拟 ?token= 路径经 AuthFlow.PRINCIPAL_ATTR 下传；Bearer 路径由 guard ScopedValue 绑定）。 */
    MediaTestExchange withPrincipal(Principal principal) {
        this.attrs.put(AuthFlow.PRINCIPAL_ATTR, principal);
        return this;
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
        return "media-player-test";
    }

    @Override
    public HttpExchange withPathVars(Map<String, String> newVars) {
        this.pathVars = new LinkedHashMap<>(newVars);
        return this;
    }

    CapturedResponse captured() {
        return captured;
    }

    /** 捕获的响应（状态/内容类型/字节；MediaReply 一律 raw() 直出）。 */
    static final class CapturedResponse implements HttpResponse {

        private int status;
        private String contentType;
        private byte[] body;

        @Override
        public void json(int status, Object body) {
            this.status = status;
            this.contentType = "application/json; charset=utf-8";
            this.body = body instanceof byte[] bytes ? bytes : String.valueOf(body).getBytes(StandardCharsets.UTF_8);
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
            raw(status, contentType, body);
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
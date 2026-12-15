package com.bb_docs.hermitix.music;

import com.bb_docs.hermitix.server.api.http.HttpExchange;
import com.bb_docs.hermitix.server.api.http.HttpRequest;
import com.bb_docs.hermitix.server.api.http.HttpResponse;

import java.nio.charset.StandardCharsets;
import java.util.LinkedHashMap;
import java.util.Map;

/**
 * 测试 HttpExchange：携带 pathVars/query/Principal，捕获端点响应。
 *
 * <p>与宿主差异：withPathVars 就地重绑并返回自身（响应捕获留在同一实例；media MediaTestExchange 同语义）。
 * 第264轮升级：支持原始字节体（GBK 歌词上传）与自定义头（Authorization）；宿主是复制新 exchange，
 * 测试替身无需复制语义——否则路由分发把响应捕获到副本，原实例断言拿到 0。
 */
final class MusicTestExchange implements HttpExchange {

    private final String method;
    private final String path;
    private final String query;
    private final byte[] body;
    private final Map<String, String> headers;
    private Map<String, String> pathVars;
    private final CapturedResponse captured = new CapturedResponse();
    private final Map<String, Object> attrs = new LinkedHashMap<>();

    MusicTestExchange(String method, String path, Map<String, String> pathVars, String query, String bodyJson) {
        this(method, path, pathVars, query,
                bodyJson == null ? null : bodyJson.getBytes(StandardCharsets.UTF_8), Map.of());
    }

    MusicTestExchange(String method, String path, Map<String, String> pathVars, String query, byte[] body) {
        this(method, path, pathVars, query, body, Map.of());
    }

    /** 第264轮 MUS-15：原始字节体 + 自定义头（GBK 歌词上传、Authorization 头等场景）。 */
    MusicTestExchange(String method, String path, Map<String, String> pathVars, String query, byte[] body,
                      Map<String, String> extraHeaders) {
        this.method = method;
        this.path = path;
        this.query = query == null ? "" : query;
        this.body = body == null ? new byte[0] : body;
        Map<String, String> hs = new LinkedHashMap<>();
        hs.put("Content-Type", "application/json");
        if (extraHeaders != null) {
            hs.putAll(extraHeaders);
        }
        this.headers = hs;
        this.pathVars = pathVars == null ? Map.of() : new LinkedHashMap<>(pathVars);
    }

    @Override
    public HttpRequest request() {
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
        return "music-ownership-test";
    }

    /** 就地重绑 pathVars 并返回自身（响应捕获留在同一实例；media MediaTestExchange 同语义）。 */
    @Override
    public HttpExchange withPathVars(Map<String, String> newVars) {
        this.pathVars = newVars == null ? Map.of() : new LinkedHashMap<>(newVars);
        return this;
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
package com.bb_docs.hermitix.server.host.http;

import com.bb_docs.hermitix.server.api.http.HttpExchange;
import com.bb_docs.hermitix.server.api.http.HttpRequest;
import com.bb_docs.hermitix.server.api.http.HttpResponse;

import java.nio.charset.StandardCharsets;
import java.util.HashMap;
import java.util.Map;

/** 宿主持有的 HttpExchange 实现：attr + traceId + 路径变量绑定 + 响应收集。 */
public final class HttpExchangeImpl implements HttpExchange {

    private final HttpRequest base;
    private final Map<String, String> pathVars;
    private final Map<String, Object> attrs = new HashMap<>();
    private final String traceId;
    private final HttpResponseImpl response;

    public HttpExchangeImpl(HttpRequest base, Map<String, String> pathVars, String traceId) {
        this.base = base;
        this.pathVars = pathVars == null ? Map.of() : Map.copyOf(pathVars);
        this.traceId = traceId;
        this.response = new HttpResponseImpl(traceId);
    }

    private HttpExchangeImpl(HttpRequest base, Map<String, String> pathVars, String traceId, HttpResponseImpl response) {
        this.base = base;
        this.pathVars = pathVars;
        this.traceId = traceId;
        this.response = response;
    }

    @Override
    public HttpRequest request() {
        return new HttpRequest(base.method(), base.path(), base.query(), base.headers(), pathVars, base.body());
    }

    @Override
    public HttpResponse response() {
        return response;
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
        return traceId;
    }

    @Override
    public HttpExchange withPathVars(Map<String, String> vars) {
        return new HttpExchangeImpl(base, vars, traceId, response);
    }

    public HttpResponseImpl responseImpl() {
        return response;
    }

    public static String readUtf8(byte[] body) {
        return new String(body, StandardCharsets.UTF_8);
    }
}

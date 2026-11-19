package com.bb_docs.hermitix.health;

import com.bb_docs.hermitix.server.api.http.HttpExchange;
import com.bb_docs.hermitix.server.api.http.HttpRequest;

import java.util.Map;

/** 测试替身：固定 GET 请求视图 + 可捕获响应。 */
final class FakeHttpExchange implements HttpExchange {

    private final HttpRequest request;
    private final FakeHttpResponse response = new FakeHttpResponse();

    FakeHttpExchange(String path) {
        this.request = new HttpRequest("GET", path, "", Map.of(), Map.of(), new byte[0]);
    }

    @Override
    public HttpRequest request() {
        return request;
    }

    @Override
    public FakeHttpResponse response() {
        return response;
    }

    @Override
    public <T> T attr(String key, Class<T> type) {
        return null;
    }

    @Override
    public void attr(String key, Object value) {
        // 测试不需要请求级属性
    }

    @Override
    public String traceId() {
        return "trace-test";
    }

    @Override
    public HttpExchange withPathVars(Map<String, String> pathVars) {
        return this;
    }
}

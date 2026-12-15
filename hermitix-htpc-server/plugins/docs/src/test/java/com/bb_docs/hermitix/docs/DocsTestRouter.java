package com.bb_docs.hermitix.docs;

import com.bb_docs.hermitix.server.api.http.HttpHandler;
import com.bb_docs.hermitix.server.api.http.Middleware;
import com.bb_docs.hermitix.server.api.http.Router;
import com.bb_docs.hermitix.server.api.http.WsHandler;

import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/**
 * 测试路由表：直接调用端点 handler，认证由 exchange 中的 Principal 替代。
 * 额外保留注册顺序清单（ordered）——路由顺序回归测试用（first-match-wins 纪律，OFF P1 批）。
 */
final class DocsTestRouter implements Router {

    record Route(String method, String path, HttpHandler handler) {
    }

    private final Map<String, Route> routes = new LinkedHashMap<>();
    private final List<Route> ordered = new ArrayList<>();

    @Override
    public Router get(String path, HttpHandler handler) {
        return add("GET", path, handler);
    }

    @Override
    public Router post(String path, HttpHandler handler) {
        return add("POST", path, handler);
    }

    @Override
    public Router put(String path, HttpHandler handler) {
        return add("PUT", path, handler);
    }

    @Override
    public Router delete(String path, HttpHandler handler) {
        return add("DELETE", path, handler);
    }

    @Override
    public Router ws(String path, WsHandler handler) {
        return this;
    }

    @Override
    public Router use(Middleware middleware) {
        return this;
    }

    @Override
    public Router get(String path, Middleware middleware, HttpHandler handler) {
        return get(path, handler);
    }

    @Override
    public Router post(String path, Middleware middleware, HttpHandler handler) {
        return post(path, handler);
    }

    @Override
    public Router put(String path, Middleware middleware, HttpHandler handler) {
        return put(path, handler);
    }

    @Override
    public Router delete(String path, Middleware middleware, HttpHandler handler) {
        return delete(path, handler);
    }

    private Router add(String method, String path, HttpHandler handler) {
        Route route = new Route(method, path, handler);
        routes.put(method + " " + path, route);
        ordered.add(route);
        return this;
    }

    Route route(String method, String path) {
        return routes.get(method + " " + path);
    }

    /** 注册顺序清单（含方法+模板）——顺序回归断言用。 */
    List<Route> ordered() {
        return List.copyOf(ordered);
    }
}

package com.bb_docs.hermitix.learn;

import com.bb_docs.hermitix.server.api.http.HttpHandler;
import com.bb_docs.hermitix.server.api.http.Middleware;
import com.bb_docs.hermitix.server.api.http.Router;
import com.bb_docs.hermitix.server.api.http.WsHandler;

import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/** 测试用 Router：登记路由表，供 G16 单测直接取 handler 调用（风格同 auth-plugin TestRouter）。 */
final class LearnTestRouter implements Router {

    record Route(String method, String path, HttpHandler handler) {
    }

    private final Map<String, Route> routes = new LinkedHashMap<>();

    @Override
    public Router get(String path, HttpHandler handler) {
        routes.put("GET " + path, new Route("GET", path, handler));
        return this;
    }

    @Override
    public Router post(String path, HttpHandler handler) {
        routes.put("POST " + path, new Route("POST", path, handler));
        return this;
    }

    @Override
    public Router put(String path, HttpHandler handler) {
        routes.put("PUT " + path, new Route("PUT", path, handler));
        return this;
    }

    @Override
    public Router delete(String path, HttpHandler handler) {
        routes.put("DELETE " + path, new Route("DELETE", path, handler));
        return this;
    }

    @Override
    public Router ws(String path, WsHandler handler) {
        return this;
    }

    @Override
    public Router use(Middleware middleware) {
        return this;
    }

    // 路由级中间件重载：G16 测的是 handler 内归属校验，中间件（认证）由 exchange attr 预置 Principal 替代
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

    List<Route> routes() {
        return new ArrayList<>(routes.values());
    }

    Route route(String method, String path) {
        return routes.get(method + " " + path);
    }
}

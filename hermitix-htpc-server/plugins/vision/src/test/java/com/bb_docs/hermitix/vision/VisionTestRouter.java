package com.bb_docs.hermitix.vision;

import com.bb_docs.hermitix.server.api.http.HttpHandler;
import com.bb_docs.hermitix.server.api.http.Middleware;
import com.bb_docs.hermitix.server.api.http.Router;
import com.bb_docs.hermitix.server.api.http.WsHandler;

import java.util.LinkedHashMap;
import java.util.Map;

/** 测试路由表：直接调用端点 handler，认证由 exchange 中的 Principal 替代。 */
final class VisionTestRouter implements Router {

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

    Route route(String method, String path) {
        return routes.get(method + " " + path);
    }
}

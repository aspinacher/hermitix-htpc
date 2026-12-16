package com.bb_docs.hermitix.parental;

import com.bb_docs.hermitix.server.api.http.HttpHandler;
import com.bb_docs.hermitix.server.api.http.HttpExchange;
import com.bb_docs.hermitix.server.api.http.Middleware;
import com.bb_docs.hermitix.server.api.http.Router;
import com.bb_docs.hermitix.server.api.http.WsHandler;

import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/**
 * 测试路由表：与 NotificationTestRouter 同形态，但<b>执行路由级中间件</b>（guard 正反 +
 * requirePermission 403 口径必须实测）。链包裹语义对齐 RouterImpl.runRouteMiddlewares。
 */
final class ParentalTestRouter implements Router {

    record Route(String method, String path, HttpHandler handler, List<Middleware> middlewares) {
    }

    private final Map<String, Route> routes = new LinkedHashMap<>();

    @Override
    public Router get(String path, HttpHandler handler) {
        routes.put("GET " + path, new Route("GET", path, handler, List.of()));
        return this;
    }

    @Override
    public Router post(String path, HttpHandler handler) {
        routes.put("POST " + path, new Route("POST", path, handler, List.of()));
        return this;
    }

    @Override
    public Router put(String path, HttpHandler handler) {
        routes.put("PUT " + path, new Route("PUT", path, handler, List.of()));
        return this;
    }

    @Override
    public Router delete(String path, HttpHandler handler) {
        routes.put("DELETE " + path, new Route("DELETE", path, handler, List.of()));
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
        routes.put("GET " + path, new Route("GET", path, handler, List.of(middleware)));
        return this;
    }

    @Override
    public Router post(String path, Middleware middleware, HttpHandler handler) {
        routes.put("POST " + path, new Route("POST", path, handler, List.of(middleware)));
        return this;
    }

    @Override
    public Router put(String path, Middleware middleware, HttpHandler handler) {
        routes.put("PUT " + path, new Route("PUT", path, handler, List.of(middleware)));
        return this;
    }

    @Override
    public Router delete(String path, Middleware middleware, HttpHandler handler) {
        routes.put("DELETE " + path, new Route("DELETE", path, handler, List.of(middleware)));
        return this;
    }

    Route route(String method, String path) {
        return routes.get(method + " " + path);
    }

    /** 执行路由（中间件洋葱 + handler），异常原样上抛（端点测试断 ApiException）。 */
    void invoke(Route route, HttpExchange exchange) throws Exception {
        HttpHandler wrapped = route.handler();
        for (Middleware m : route.middlewares()) {
            HttpHandler inner = wrapped;
            wrapped = ex -> m.handle(ex, ignored -> inner.handle(ex));
        }
        wrapped.handle(exchange);
    }
}

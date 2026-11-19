package com.bb_docs.hermitix.health;

import com.bb_docs.hermitix.server.api.http.HttpHandler;
import com.bb_docs.hermitix.server.api.http.Middleware;
import com.bb_docs.hermitix.server.api.http.Router;
import com.bb_docs.hermitix.server.api.http.WsHandler;

import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/** 测试替身：按 method+path 记录登记的路由（真实验证留待 P0-10 宿主冒烟）。 */
final class FakeRouter implements Router {

    final Map<String, HttpHandler> handlers = new LinkedHashMap<>();
    final List<String> wsPaths = new ArrayList<>();
    final List<Middleware> middlewares = new ArrayList<>();

    HttpHandler handler(String method, String path) {
        return handlers.get(method + " " + path);
    }

    @Override
    public Router get(String path, HttpHandler handler) {
        handlers.put("GET " + path, handler);
        return this;
    }

    @Override
    public Router post(String path, HttpHandler handler) {
        handlers.put("POST " + path, handler);
        return this;
    }

    @Override
    public Router put(String path, HttpHandler handler) {
        handlers.put("PUT " + path, handler);
        return this;
    }

    @Override
    public Router delete(String path, HttpHandler handler) {
        handlers.put("DELETE " + path, handler);
        return this;
    }

    @Override
    public Router ws(String path, WsHandler handler) {
        wsPaths.add(path);
        return this;
    }

    // 路由级中间件重载（测试替身：只登记，中间件效果由 RouterImpl 单测覆盖）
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

    @Override
    public Router use(Middleware middleware) {
        middlewares.add(middleware);
        return this;
    }
}

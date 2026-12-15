package com.bb_docs.hermitix.media;

import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import com.bb_docs.hermitix.server.api.http.HttpExchange;
import com.bb_docs.hermitix.server.api.http.HttpHandler;
import com.bb_docs.hermitix.server.api.http.Middleware;
import com.bb_docs.hermitix.server.api.http.RoutePath;
import com.bb_docs.hermitix.server.api.http.Router;
import com.bb_docs.hermitix.server.api.http.WsHandler;

import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.Optional;

/**
 * 测试路由表：**按注册顺序 first-match-wins**（与宿主 RouterImpl.invokeRoute 同匹配语义，RoutePath 复用）。
 *
 * <p>与 music 测试路由的差异：必须保序——本批功能点依赖「静态段 /api/media/favorites 先于 /api/media/{id} 注册」，
 * 乱序 map 无法验证该约束（见 MediaPlayerRouteOrderTest）。中间件不执行（Principal 由 exchange attr 预置）。
 */
final class MediaTestRouter implements Router {

    record Route(String method, String template, HttpHandler handler) {
    }

    private final List<Route> routes = new ArrayList<>();

    @Override
    public Router get(String path, HttpHandler handler) {
        routes.add(new Route("GET", path, handler));
        return this;
    }

    @Override
    public Router post(String path, HttpHandler handler) {
        routes.add(new Route("POST", path, handler));
        return this;
    }

    @Override
    public Router put(String path, HttpHandler handler) {
        routes.add(new Route("PUT", path, handler));
        return this;
    }

    @Override
    public Router delete(String path, HttpHandler handler) {
        routes.add(new Route("DELETE", path, handler));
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

    /**
     * 按注册顺序分发（first-match-wins；路径+方法都命中才执行 handler，与宿主 RouterImpl 同语义）。
     */
    void dispatch(HttpExchange exchange) throws Exception {
        String path = exchange.request().path();
        String method = exchange.request().method();
        boolean pathMatched = false;
        for (Route route : routes) {
            Optional<Map<String, String>> vars = RoutePath.match(route.template(), path);
            if (vars.isEmpty()) {
                continue;
            }
            pathMatched = true;
            if (!route.method().equals(method)) {
                continue;
            }
            HttpExchange bound = exchange.withPathVars(vars.get());
            route.handler().handle(bound);
            return;
        }
        if (pathMatched) {
            throw new ApiException(ErrorCode.METHOD_NOT_ALLOWED, "方法不允许: " + method + " " + path);
        }
        throw new ApiException(ErrorCode.NOT_FOUND, "路径不存在: " + path);
    }

    int routeCount() {
        return routes.size();
    }
}
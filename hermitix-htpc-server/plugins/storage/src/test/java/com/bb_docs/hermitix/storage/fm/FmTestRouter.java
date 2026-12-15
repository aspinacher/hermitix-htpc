package com.bb_docs.hermitix.storage.fm;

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
 * Test router: registration-order first-match-wins (same matching semantics as the host RouterImpl,
 * RoutePath reused). Middleware is not executed (permission tests drive adminGuard directly).
 */
final class FmTestRouter implements Router {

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
        return this;}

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

    /** Dispatch by registration order; path+method must both match; 405 on method mismatch, 404 otherwise. */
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
            throw new ApiException(ErrorCode.METHOD_NOT_ALLOWED, "method not allowed: " + method + " " + path);
        }
        throw new ApiException(ErrorCode.NOT_FOUND, "path not found: " + path);
    }

    int routeCount() {
        return routes.size();
    }
}

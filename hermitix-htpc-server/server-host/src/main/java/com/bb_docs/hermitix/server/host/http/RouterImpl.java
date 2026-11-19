package com.bb_docs.hermitix.server.host.http;

import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import com.bb_docs.hermitix.server.api.http.HttpExchange;
import com.bb_docs.hermitix.server.api.http.HttpHandler;
import com.bb_docs.hermitix.server.api.http.Middleware;
import com.bb_docs.hermitix.server.api.http.RoutePath;
import com.bb_docs.hermitix.server.api.http.WsHandler;

import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Optional;
import java.util.regex.Pattern;

/** 宿主持有的路由表：插件登记 + 洋葱中间件 + 404/405 兜底（01 §2.3）。 */
public final class RouterImpl implements com.bb_docs.hermitix.server.api.http.Router {

    /** 已登记路由（含插件 id，供 /plugins 与调试；middlewares=路由级前置中间件）。 */
    public record Route(String pluginId, String method, String template, Pattern pattern, HttpHandler handler,
                        WsHandler wsHandler, List<Middleware> middlewares) {

        Route(String pluginId, String method, String template, Pattern pattern, HttpHandler handler,
                WsHandler wsHandler) {
            this(pluginId, method, template, pattern, handler, wsHandler, List.of());
        }
    }

    private final List<Route> routes = new ArrayList<>();
    private final List<Middleware> middlewares = new ArrayList<>();

    @Override
    public synchronized com.bb_docs.hermitix.server.api.http.Router get(String path, HttpHandler handler) {
        routes.add(new Route(currentPlugin(), "GET", path, pattern(path), handler, null, List.of()));
        return this;
    }

    @Override
    public synchronized com.bb_docs.hermitix.server.api.http.Router get(String path, Middleware middleware,
            HttpHandler handler) {
        routes.add(new Route(currentPlugin(), "GET", path, pattern(path), handler, null, List.of(middleware)));
        return this;
    }

    @Override
    public synchronized com.bb_docs.hermitix.server.api.http.Router post(String path, HttpHandler handler) {
        routes.add(new Route(currentPlugin(), "POST", path, pattern(path), handler, null, List.of()));
        return this;
    }

    @Override
    public synchronized com.bb_docs.hermitix.server.api.http.Router post(String path, Middleware middleware,
            HttpHandler handler) {
        routes.add(new Route(currentPlugin(), "POST", path, pattern(path), handler, null, List.of(middleware)));
        return this;
    }

    @Override
    public synchronized com.bb_docs.hermitix.server.api.http.Router put(String path, HttpHandler handler) {
        routes.add(new Route(currentPlugin(), "PUT", path, pattern(path), handler, null, List.of()));
        return this;
    }

    @Override
    public synchronized com.bb_docs.hermitix.server.api.http.Router put(String path, Middleware middleware,
            HttpHandler handler) {
        routes.add(new Route(currentPlugin(), "PUT", path, pattern(path), handler, null, List.of(middleware)));
        return this;
    }

    @Override
    public synchronized com.bb_docs.hermitix.server.api.http.Router delete(String path, HttpHandler handler) {
        routes.add(new Route(currentPlugin(), "DELETE", path, pattern(path), handler, null, List.of()));
        return this;
    }

    @Override
    public synchronized com.bb_docs.hermitix.server.api.http.Router delete(String path, Middleware middleware,
            HttpHandler handler) {
        routes.add(new Route(currentPlugin(), "DELETE", path, pattern(path), handler, null, List.of(middleware)));
        return this;
    }

    @Override
    public synchronized com.bb_docs.hermitix.server.api.http.Router ws(String path, WsHandler handler) {
        routes.add(new Route(currentPlugin(), "WS", path, pattern(path), null, handler));
        return this;
    }

    @Override
    public synchronized com.bb_docs.hermitix.server.api.http.Router use(Middleware middleware) {
        middlewares.add(middleware);
        return this;
    }

    private static Pattern pattern(String template) {
        // 与 api RoutePath 同构：路径模板 → 编译正则
        StringBuilder sb = new StringBuilder("^");
        for (String seg : template.split("/", -1)) {
            if (seg.isEmpty()) {
                continue;
            }
            sb.append('/');
            if (seg.startsWith("{") && seg.endsWith("}")) {
                sb.append("([^/]+)");
            } else {
                sb.append(java.util.regex.Pattern.quote(seg));
            }
        }
        sb.append('$');
        return Pattern.compile(sb.toString());
    }

    /** 中间件 + 路由分发（洋葱：后注册的中间件先执行）。 */
    public void dispatch(HttpExchange exchange) throws Exception {
        Middleware chain = buildChain(exchange);
        chain.handle(exchange, exchange2 -> { });
    }

    private Middleware buildChain(HttpExchange exchange) {
        // 由内向外：路由执行在最内层；中间件逆序包裹
        Middleware core = (ex, chain) -> invokeRoute(ex);
        Middleware wrapped = core;
        // 正序遍历：后 use 的中间件成为最外层（后注册先执行）
        for (Middleware m : middlewares) {
            Middleware inner = wrapped;
            wrapped = (ex, chain) -> m.handle(ex, ex2 -> inner.handle(ex2, ignored -> { }));
        }
        return wrapped;
    }

    private void invokeRoute(HttpExchange exchange) throws Exception {
        String path = exchange.request().path();
        boolean pathMatched = false;
        for (Route route : routes) {
            Optional<Map<String, String>> vars = RoutePath.match(route.template(), path);
            if (vars.isEmpty()) {
                continue;
            }
            pathMatched = true;
            if (!route.method().equals(exchange.request().method())) {
                continue;
            }
            HttpExchange bound = exchange.withPathVars(vars.get());
            runRouteMiddlewares(route, bound);
            return;
        }
        if (pathMatched) {
            throw new ApiException(ErrorCode.METHOD_NOT_ALLOWED, "方法不允许: " + exchange.request().method() + " " + path);
        }
        throw new ApiException(ErrorCode.NOT_FOUND, "路径不存在: " + path);
    }

    /** 路由级中间件洋葱包裹 handler（后注册先执行；无中间件直达 handler）。 */
    private static void runRouteMiddlewares(Route route, HttpExchange exchange) throws Exception {
        HttpHandler core = route.handler();
        Middleware wrapped = (ex, chain) -> core.handle(ex);
        for (int i = route.middlewares().size() - 1; i >= 0; i--) {
            Middleware m = route.middlewares().get(i);
            Middleware inner = wrapped;
            wrapped = (ex, chain) -> m.handle(ex, ex2 -> inner.handle(ex2, ignored -> { }));
        }
        wrapped.handle(exchange, ex -> { });
    }

    public synchronized List<Route> routes() {
        return List.copyOf(routes);
    }

    /** WS 路由（宿主装配 pipeline 用）。 */
    public synchronized List<Route> wsRoutes() {
        return routes.stream().filter(r -> r.method().equals("WS")).toList();
    }

    private String currentPlugin() {
        // TODO(P0-10 接入): 由 ThreadLocal<LoadedPlugin> 提供当前注册插件；宿主自注册路由用 "host"
        String id = CurrentPlugin.id();
        return id == null ? "host" : id;
    }

    /** 路由匹配测试视图：method+template → 是否命中（供 P0-10 冒烟与 04 契约核对）。 */
    public synchronized Map<String, String> routeIndex() {
        Map<String, String> index = new LinkedHashMap<>();
        for (Route r : routes) {
            index.put(r.method() + " " + r.template(), r.pluginId());
        }
        return index;
    }
}

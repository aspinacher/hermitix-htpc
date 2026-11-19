package com.bb_docs.hermitix.server.http;

import java.util.ArrayList;
import java.util.List;
import java.util.regex.Matcher;
import java.util.regex.Pattern;

/// 极简路由器：方法 + 路径模板（{param}）→ 处理器。
/// 中间件签名： BiConsumer<Ctx, Runnable> —— 调 next.run() 继续链，不调则终止。
public class Router {
    public interface Handler {
        void handle(Ctx ctx) throws Exception;
    }

    public interface Middleware {
        void handle(Ctx ctx, Next next) throws Exception;
    }

    /// 可抛异常的“继续链”动作。
    @FunctionalInterface
    public interface Next {
        void run() throws Exception;
    }

    private record Route(String method, Pattern pattern, List<String> paramNames, List<Middleware> middlewares, Handler endpoint) {}

    private final List<Route> routes = new ArrayList<>();
    private final List<Middleware> globalMiddlewares = new ArrayList<>();

    public void use(Middleware middleware) { globalMiddlewares.add(middleware); }

    public void get(String path, Handler endpoint) { add("GET", path, List.of(), endpoint); }
    public void post(String path, Handler endpoint) { add("POST", path, List.of(), endpoint); }
    public void put(String path, Handler endpoint) { add("PUT", path, List.of(), endpoint); }
    public void delete(String path, Handler endpoint) { add("DELETE", path, List.of(), endpoint); }

    public void get(String path, List<Middleware> middlewares, Handler endpoint) { add("GET", path, middlewares, endpoint); }
    public void post(String path, List<Middleware> middlewares, Handler endpoint) { add("POST", path, middlewares, endpoint); }
    public void put(String path, List<Middleware> middlewares, Handler endpoint) { add("PUT", path, middlewares, endpoint); }
    public void delete(String path, List<Middleware> middlewares, Handler endpoint) { add("DELETE", path, middlewares, endpoint); }

    private void add(String method, String path, List<Middleware> middlewares, Handler endpoint) {
        List<String> names = new ArrayList<>();
        StringBuilder regex = new StringBuilder("^");
        for (String seg : path.split("/")) {
            if (seg.isEmpty()) continue;
            if (seg.startsWith("{") && seg.endsWith("}")) {
                names.add(seg.substring(1, seg.length() - 1));
                regex.append("/([^/]+)");
            } else {
                regex.append("/").append(Pattern.quote(seg));
            }
        }
        regex.append("/?$");
        routes.add(new Route(method, Pattern.compile(regex.toString()), names, middlewares, endpoint));
    }

    /// 匹配并执行；未命中返回 404。
    public boolean handle(Ctx ctx) throws Exception {
        for (Route route : routes) {
            if (!route.method().equalsIgnoreCase(ctx.method())) continue;
            Matcher m = route.pattern().matcher(ctx.path());
            if (!m.matches()) continue;
            for (int i = 0; i < route.paramNames().size(); i++) {
                ctx.param(route.paramNames().get(i), m.group(i + 1));
            }
            // 中间件洋葱：从全局末尾到端点逐层包裹
            Handler terminal = route.endpoint();
            for (int i = route.middlewares().size() - 1; i >= 0; i--) {
                Middleware mw = route.middlewares().get(i);
                Handler next = terminal;
                terminal = c -> mw.handle(c, () -> next.handle(c));
            }
            for (int i = globalMiddlewares.size() - 1; i >= 0; i--) {
                Middleware mw = globalMiddlewares.get(i);
                Handler next = terminal;
                terminal = c -> mw.handle(c, () -> next.handle(c));
            }
            terminal.handle(ctx);
            return true;
        }
        return false;
    }
}

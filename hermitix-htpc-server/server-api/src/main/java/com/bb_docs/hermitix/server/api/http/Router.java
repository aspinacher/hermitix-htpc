package com.bb_docs.hermitix.server.api.http;

/** Router SPI：插件 start 阶段登记路由；宿主持有路由表并做 404/405。 */
public interface Router {

    Router get(String path, HttpHandler handler);

    Router post(String path, HttpHandler handler);

    Router put(String path, HttpHandler handler);

    Router delete(String path, HttpHandler handler);

    /** WebSocket 端点（宿主把 WS 握手后的帧交换适配给 handler）。 */
    Router ws(String path, WsHandler handler);

    /** 中间件（全局，洋葱模型；后注册的先执行）。 */
    Router use(Middleware middleware);

    /** 路由级中间件（仅该路由执行前运行；多级可传数组，按序包裹）。 */
    Router get(String path, Middleware middleware, HttpHandler handler);

    Router post(String path, Middleware middleware, HttpHandler handler);

    Router put(String path, Middleware middleware, HttpHandler handler);

    Router delete(String path, Middleware middleware, HttpHandler handler);
}

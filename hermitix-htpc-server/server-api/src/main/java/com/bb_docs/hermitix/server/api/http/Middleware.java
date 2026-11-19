package com.bb_docs.hermitix.server.api.http;

/** 洋葱中间件：调用 chain.proceed 放行，或自行短路响应。 */
public interface Middleware {

    void handle(HttpExchange exchange, MiddlewareChain chain) throws Exception;
}

package com.bb_docs.hermitix.server.api.http;

/** 中间件链推进句柄。 */
public interface MiddlewareChain {

    void proceed(HttpExchange exchange) throws Exception;
}

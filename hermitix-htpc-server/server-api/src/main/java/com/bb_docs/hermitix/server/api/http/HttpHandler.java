package com.bb_docs.hermitix.server.api.http;

/** 路由处理函数：抛出的异常由宿主统一转错误信封。 */
@FunctionalInterface
public interface HttpHandler {

    void handle(HttpExchange exchange) throws Exception;
}

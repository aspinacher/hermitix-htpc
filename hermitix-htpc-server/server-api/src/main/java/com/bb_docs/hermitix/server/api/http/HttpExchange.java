package com.bb_docs.hermitix.server.api.http;

/** 一次请求/应答交换：handler 与中间件的操作对象。 */
public interface HttpExchange {

    HttpRequest request();

    HttpResponse response();

    /** 请求级属性（中间件→handler 传值，如 Principal、traceId）。 */
    <T> T attr(String key, Class<T> type);

    void attr(String key, Object value);

    String traceId();

    /** 路由命中后绑定路径变量（宿主复制出新 exchange，插件侧无感）。 */
    HttpExchange withPathVars(java.util.Map<String, String> pathVars);
}

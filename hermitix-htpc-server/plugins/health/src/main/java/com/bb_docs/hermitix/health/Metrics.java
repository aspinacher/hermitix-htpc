package com.bb_docs.hermitix.health;

import com.bb_docs.hermitix.server.api.http.HttpExchange;
import com.bb_docs.hermitix.server.api.http.HttpHandler;

import java.util.Map;

/** 指标名常量 + HttpHandler 计数/计时装饰（路由级最小指标集）。 */
public final class Metrics {

    public static final String HTTP_REQUESTS = "hermitix_http_requests";
    public static final String HTTP_REQUEST_DURATION = "hermitix_http_request_duration_seconds";
    public static final String HEALTH_CHECK_FAILURES = "hermitix_health_check_failures";

    private Metrics() {
    }

    /** 包装 HttpHandler：请求计数 + 耗时计时（labels 带 route）。 */
    public static HttpHandler timed(MetricsRegistry registry, String route, HttpHandler delegate) {
        return exchange -> {
            registry.increment(HTTP_REQUESTS, Map.of("route", route), 1);
            long t0 = System.nanoTime();
            try {
                delegate.handle(exchange);
            } finally {
                registry.record(HTTP_REQUEST_DURATION, Map.of("route", route), System.nanoTime() - t0);
            }
        };
    }
}

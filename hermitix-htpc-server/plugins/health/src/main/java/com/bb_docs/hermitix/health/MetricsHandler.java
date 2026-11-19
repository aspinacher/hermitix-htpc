package com.bb_docs.hermitix.health;

import com.bb_docs.hermitix.server.api.http.HttpExchange;
import com.bb_docs.hermitix.server.api.http.HttpHandler;

import java.nio.charset.StandardCharsets;

/** GET /metrics：Prometheus 文本格式（text/plain; version=0.0.4）。 */
public final class MetricsHandler implements HttpHandler {

    public static final String CONTENT_TYPE = "text/plain; version=0.0.4";

    private final MetricsRegistry metrics;

    public MetricsHandler(MetricsRegistry metrics) {
        this.metrics = metrics;
    }

    @Override
    public void handle(HttpExchange exchange) {
        byte[] body = metrics.render().getBytes(StandardCharsets.UTF_8);
        exchange.response().raw(200, CONTENT_TYPE, body);
    }
}

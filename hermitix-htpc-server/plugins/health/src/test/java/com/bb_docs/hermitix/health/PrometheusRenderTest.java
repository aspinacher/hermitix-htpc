package com.bb_docs.hermitix.health;

import org.junit.jupiter.api.Test;

import java.util.Map;

import static org.junit.jupiter.api.Assertions.*;

/** Prometheus 文本格式输出：TYPE 行、_total/_count/_sum/_max 后缀、标签排序与转义、名合法化、空态。 */
class PrometheusRenderTest {

    private final MetricsRegistry metrics = new MetricsRegistry();

    @Test
    void rendersCounterWithTypeAndTotalSuffix() {
        metrics.increment(Metrics.HTTP_REQUESTS, Map.of("route", "/health"), 2);
        String text = metrics.render();
        assertTrue(text.contains("# TYPE hermitix_http_requests_total counter"));
        assertTrue(text.contains("hermitix_http_requests_total{route=\"/health\"} 2"));
    }

    @Test
    void rendersTimerAsSummaryWithCountSumMax() {
        metrics.record(Metrics.HTTP_REQUEST_DURATION, Map.of("route", "/health"), 2500000L);
        String text = metrics.render();
        assertTrue(text.contains("# TYPE hermitix_http_request_duration_seconds summary"));
        assertTrue(text.contains("hermitix_http_request_duration_seconds_count{route=\"/health\"} 1"));
        assertTrue(text.contains("hermitix_http_request_duration_seconds_sum{route=\"/health\"} 0.0025"));
        assertTrue(text.contains("hermitix_http_request_duration_seconds_max{route=\"/health\"} 0.0025"));
    }

    @Test
    void sortsLabelsAndSeriesDeterministically() {
        metrics.increment("hermitix_b", Map.of("z", "1", "a", "2"), 1);
        metrics.increment("hermitix_a", 1);
        String text = metrics.render();
        int a = text.indexOf("hermitix_a_total");
        int b = text.indexOf("hermitix_b_total");
        assertTrue(a >= 0 && b >= 0 && a < b);
        assertTrue(text.contains("hermitix_b_total{a=\"2\",z=\"1\"} 1"));
        assertEquals(text, metrics.render());
    }

    @Test
    void escapesQuotesAndBackslashesInLabelValues() {
        String raw = "a" + (char) 34 + "b" + (char) 92 + "c";
        String escaped = "a" + (char) 92 + (char) 34 + "b" + (char) 92 + (char) 92 + "c";
        metrics.increment(Metrics.HTTP_REQUESTS, Map.of("route", raw), 1);
        assertTrue(metrics.render().contains("route=\"" + escaped + "\""));
    }

    @Test
    void sanitizesInvalidMetricNameCharacters() {
        metrics.increment("hermitix.http-requests!", 1);
        assertTrue(metrics.render().contains("# TYPE hermitix_http_requests__total counter"));
    }

    @Test
    void emptyRegistryRendersEmptyText() {
        assertEquals("", metrics.render());
    }
}

package com.bb_docs.hermitix.health;

import org.junit.jupiter.api.Test;

import java.math.BigDecimal;
import java.util.Map;

import static org.junit.jupiter.api.Assertions.*;

/** 计数器与计时器的登记/读取语义。 */
class MetricsRegistryTest {

    private final MetricsRegistry metrics = new MetricsRegistry();

    @Test
    void counterAccumulatesDelta() {
        metrics.increment("hermitix_http_requests");
        metrics.increment("hermitix_http_requests", 4);
        assertEquals(5, metrics.counterValue("hermitix_http_requests"));
    }

    @Test
    void counterIsolatesLabelSets() {
        metrics.increment(Metrics.HTTP_REQUESTS, Map.of("route", "/health"), 1);
        metrics.increment(Metrics.HTTP_REQUESTS, Map.of("route", "/plugins"), 3);
        assertEquals(1, metrics.counterValue(Metrics.HTTP_REQUESTS, Map.of("route", "/health")));
        assertEquals(3, metrics.counterValue(Metrics.HTTP_REQUESTS, Map.of("route", "/plugins")));
        assertEquals(0, metrics.counterValue(Metrics.HTTP_REQUESTS, Map.of("route", "/metrics")));
    }

    @Test
    void counterRejectsNegativeDelta() {
        assertThrows(IllegalArgumentException.class, () -> metrics.increment("m", -1));
    }

    @Test
    void timerTracksCountSumMax() {
        metrics.record("hermitix_http_request_duration_seconds", 1000000L);
        metrics.record("hermitix_http_request_duration_seconds", 3000000L);
        metrics.record("hermitix_http_request_duration_seconds", 2000000L);
        assertEquals(3, metrics.timerCount("hermitix_http_request_duration_seconds"));
        assertEquals(0, metrics.timerSumSeconds("hermitix_http_request_duration_seconds")
                .compareTo(new BigDecimal("0.006")));
        assertEquals(0, metrics.timerMaxSeconds("hermitix_http_request_duration_seconds")
                .compareTo(new BigDecimal("0.003")));
    }

    @Test
    void timerIsolatesLabelSets() {
        metrics.record(Metrics.HTTP_REQUEST_DURATION, Map.of("route", "/health"), 1000000L);
        metrics.record(Metrics.HTTP_REQUEST_DURATION, Map.of("route", "/plugins"), 5000000L);
        assertEquals(1, metrics.timerCount(Metrics.HTTP_REQUEST_DURATION, Map.of("route", "/health")));
        assertEquals(0, metrics.timerMaxSeconds(Metrics.HTTP_REQUEST_DURATION, Map.of("route", "/health"))
                .compareTo(new BigDecimal("0.001")));
        assertEquals(0, metrics.timerMaxSeconds(Metrics.HTTP_REQUEST_DURATION, Map.of("route", "/plugins"))
                .compareTo(new BigDecimal("0.005")));
    }

    @Test
    void missingSeriesReadsAsZero() {
        assertEquals(0, metrics.counterValue("hermitix_absent"));
        assertEquals(0, metrics.timerCount("hermitix_absent"));
        assertEquals(0, metrics.timerSumSeconds("hermitix_absent").compareTo(BigDecimal.ZERO));
        assertEquals(0, metrics.timerMaxSeconds("hermitix_absent").compareTo(BigDecimal.ZERO));
    }
}

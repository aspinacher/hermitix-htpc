package com.bb_docs.hermitix.server.api.http;

import org.junit.jupiter.api.Test;

import java.util.Map;
import java.util.Optional;

import static org.junit.jupiter.api.Assertions.*;

class RoutePathTest {

    @Test
    void staticPathMatchesExactly() {
        Optional<Map<String, String>> m = RoutePath.match("/healthz", "/healthz");
        assertTrue(m.isPresent());
        assertTrue(m.get().isEmpty());
    }

    @Test
    void singleParamExtracted() {
        Optional<Map<String, String>> m = RoutePath.match("/api/media/{id}", "/api/media/42");
        assertTrue(m.isPresent());
        assertEquals("42", m.get().get("id"));
    }

    @Test
    void multiParamAndPrefix() {
        Optional<Map<String, String>> m = RoutePath.match("/api/catalog/download/{releaseId}", "/api/catalog/download/r-9");
        assertTrue(m.isPresent());
        assertEquals("r-9", m.get().get("releaseId"));
        Optional<Map<String, String>> m2 = RoutePath.match("/api/media/{id}/play", "/api/media/7/play");
        assertEquals("7", m2.orElseThrow().get("id"));
    }

    @Test
    void mismatchReturnsEmpty() {
        assertTrue(RoutePath.match("/api/media/{id}/play", "/api/media/7/stream").isEmpty());
        assertTrue(RoutePath.match("/api/media/{id}", "/api/media").isEmpty());
        assertTrue(RoutePath.match("/api/media/{id}", "/api/media/7/extra").isEmpty());
    }

    @Test
    void noFalsePositiveOnPrefixCollision() {
        // /api/media 不应命中 /api/media2 模板
        assertTrue(RoutePath.match("/api/media2", "/api/media").isEmpty());
    }
}

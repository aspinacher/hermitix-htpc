package com.bb_docs.hermitix.storage.fm;

import com.fasterxml.jackson.databind.JsonNode;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertTrue;

/** FM-16 capacity statistics: aggregation, Top-N, type distribution, TTL cache. */
class FmUsageEndpointsTest {

    private FmTestFixture fx;

    @BeforeEach
    void setUp() {
        fx = FmTestFixture.start();
        fx.store.seed(FmTestFixture.BUCKET, "photos/a.jpg", 100, "image/jpeg");
        fx.store.seed(FmTestFixture.BUCKET, "photos/b.jpg", 300, "image/jpeg");
        fx.store.seed(FmTestFixture.BUCKET, "photos/deep/c.mp4", 1000, "video/mp4");
        fx.store.seed(FmTestFixture.BUCKET, "docs/d.pdf", 500, "application/pdf");
        fx.store.seed(FmTestFixture.BUCKET, "notes.txt", 50, "text/plain");
    }

    @AfterEach
    void tearDown() {
        if (fx != null) {
            fx.close();
        }
    }

    @Test
    @DisplayName("FM-16 bucket totals: bytes + object count across prefixes")
    void bucketTotals() throws Exception {
        FmTestFixture.Result result = fx.call("GET", "/api/file/usage", null, null);
        assertEquals(200, result.status());
        JsonNode body = fx.json(result);
        assertEquals(FmTestFixture.BUCKET, body.get("bucket").asText());
        assertEquals(5, body.get("objectCount").asInt());
        assertEquals(100 + 300 + 1000 + 500 + 50, body.get("totalBytes").asLong());
        assertFalse(body.get("cached").asBoolean());
        assertEquals(FmUsageService.CACHE_TTL_SECONDS, body.get("cacheTtlSeconds").asInt());
    }

    @Test
    @DisplayName("FM-16 top prefixes + largest objects + type distribution")
    void topNSlices() throws Exception {
        FmTestFixture.Result result = fx.call("GET", "/api/file/usage", null, null);
        JsonNode body = fx.json(result);
        JsonNode topPrefixes = body.get("topPrefixes");
        assertTrue(topPrefixes.size() >= 3);
        // photos group: 100+300+1000 = 1400 bytes -> first
        assertEquals("photos/", topPrefixes.get(0).get("prefix").asText());
        assertEquals(1400, topPrefixes.get(0).get("bytes").asLong());
        assertEquals(3, topPrefixes.get(0).get("count").asInt());
        JsonNode largest = body.get("largest");
        assertEquals("photos/deep/c.mp4", largest.get(0).get("key").asText());
        assertEquals(1000, largest.get(0).get("size").asLong());
        JsonNode types = body.get("typeDistribution");
        // mp4 group: 1000 bytes -> first
        assertEquals("mp4", types.get(0).get("type").asText());
        assertEquals(1000, types.get(0).get("bytes").asLong());
    }

    @Test
    @DisplayName("FM-16 prefix drill-down scopes the aggregation")
    void prefixDrillDown() throws Exception {
        FmTestFixture.Result result = fx.call("GET", "/api/file/usage", "prefix=photos/", null);
        assertEquals(200, result.status());
        JsonNode body = fx.json(result);
        assertEquals(3, body.get("objectCount").asInt());
        assertEquals(1400, body.get("totalBytes").asLong());
    }

    @Test
    @DisplayName("FM-16 TTL cache: second call cached, refresh=true recomputes")
    void cacheBehavior() throws Exception {
        fx.call("GET", "/api/file/usage", null, null);
        FmTestFixture.Result cached = fx.call("GET", "/api/file/usage", null, null);
        assertEquals(200, cached.status());
        assertTrue(fx.json(cached).get("cached").asBoolean());
        FmTestFixture.Result refreshed = fx.call("GET", "/api/file/usage", "refresh=true", null);
        assertEquals(200, refreshed.status());
        assertFalse(fx.json(refreshed).get("cached").asBoolean());
    }

    @Test
    @DisplayName("FM-16 usage excludes trash tombstones")
    void excludesTombstones() throws Exception {
        fx.call("DELETE", "/api/file/object", "key=photos/a.jpg", null);
        FmTestFixture.Result result = fx.call("GET", "/api/file/usage", "refresh=true", null);
        assertEquals(200, result.status());
        JsonNode body = fx.json(result);
        assertEquals(4, body.get("objectCount").asInt());
        assertEquals(100 + 300 + 1000 + 500 + 50 - 100, body.get("totalBytes").asLong());
    }
}

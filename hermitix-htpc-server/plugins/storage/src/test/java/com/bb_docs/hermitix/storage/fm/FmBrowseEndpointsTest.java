package com.bb_docs.hermitix.storage.fm;

import com.fasterxml.jackson.databind.JsonNode;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * FM-01 browse + FM-02 metadata + FM-22 search/filter over the HTTP surface (test router, no
 * middleware — permission covered by FmPermissionTest).
 */
class FmBrowseEndpointsTest {

    private FmTestFixture fx;

    @BeforeEach
    void setUp() {
        fx = FmTestFixture.start();
        fx.store.seed(FmTestFixture.BUCKET, "photos/a.jpg", 100, "image/jpeg");
        fx.store.seed(FmTestFixture.BUCKET, "photos/sub/b.jpg", 200, "image/png");
        fx.store.seed(FmTestFixture.BUCKET, "docs/c.pdf", 300, "application/pdf");
        fx.store.seed(FmTestFixture.BUCKET, "notes.txt", 50, "text/plain");
    }

    @AfterEach
    void tearDown() {
        if (fx != null) {
            fx.close();
        }
    }

    @Test
    @DisplayName("FM-01 buckets: configured profiles listed, global marked default")
    void bucketsListed() throws Exception {
        FmTestFixture.Result result = fx.call("GET", "/api/file/buckets", null, null);
        assertEquals(200, result.status());
        JsonNode buckets = fx.json(result).get("buckets");
        assertEquals(1, buckets.size());
        assertEquals(FmTestFixture.BUCKET, buckets.get(0).get("bucket").asText());
        assertTrue(buckets.get(0).get("isDefault").asBoolean());
        assertFalse(buckets.get(0).has("secretKey"), "profile listing must never expose credentials");
    }

    @Test
    @DisplayName("FM-01 hierarchy list: common prefixes + objects at root")
    void hierarchyList() throws Exception {
        FmTestFixture.Result result = fx.call("GET", "/api/file/objects", null, null);
        assertEquals(200, result.status());
        JsonNode body = fx.json(result);
        assertEquals("hierarchy", body.get("mode").asText());
        JsonNode prefixes = body.get("prefixEntries");
        assertEquals(2, prefixes.size());
        // S3 merged-sorted stream order: docs/ before photos/
        assertEquals("docs/", prefixes.get(0).get("prefix").asText());
        assertEquals("photos/", prefixes.get(1).get("prefix").asText());
        // notes.txt sits at root level -> one object, no nesting
        assertEquals(1, body.get("count").asInt());
        assertEquals("notes.txt", body.get("items").get(0).get("key").asText());
    }

    @Test
    @DisplayName("FM-01 hierarchy drill-down: prefix contents + nested common prefix")
    void hierarchyDrillDown() throws Exception {
        FmTestFixture.Result result = fx.call("GET", "/api/file/objects", "prefix=photos/", null);
        assertEquals(200, result.status());
        JsonNode body = fx.json(result);
        assertEquals(1, body.get("count").asInt());
        assertEquals("photos/a.jpg", body.get("items").get(0).get("key").asText());
        assertEquals("a.jpg", body.get("items").get(0).get("name").asText());
        assertEquals(1, body.get("prefixEntries").size());
        assertEquals("photos/sub/", body.get("prefixEntries").get(0).get("prefix").asText());
    }

    @Test
    @DisplayName("FM-01 marker pagination: maxKeys caps page, truncated + nextMarker continue")
    void markerPagination() throws Exception {
        FmTestFixture.Result first = fx.call("GET", "/api/file/objects", "delimiter=none&maxKeys=2", null);
        assertEquals(200, first.status());
        JsonNode body = fx.json(first);
        assertEquals("flat", body.get("mode").asText());
        assertEquals(2, body.get("count").asInt());
        assertTrue(body.get("truncated").asBoolean());
        String marker = body.get("nextMarker").asText();
        assertNotNull(marker);
        FmTestFixture.Result second = fx.call("GET", "/api/file/objects", "delimiter=none&maxKeys=2&marker=" + marker, null);
        assertEquals(200, second.status());
        JsonNode body2 = fx.json(second);
        assertEquals(2, body2.get("count").asInt());
        // keys across pages must not overlap
        String firstKey = body.get("items").get(1).get("key").asText();
        String secondKey = body2.get("items").get(0).get("key").asText();
        assertTrue(secondKey.compareTo(firstKey) > 0, "pages must continue after marker");
    }

    @Test
    @DisplayName("FM-01 maxKeys clamped to Q-FM-10 ceiling (1000), invalid value 400")
    void maxKeysHandling() throws Exception {
        FmTestFixture.Result ok = fx.call("GET", "/api/file/objects", "delimiter=none&maxKeys=5000", null);
        assertEquals(200, ok.status());
        FmTestFixture.Result bad = fx.call("GET", "/api/file/objects", "delimiter=none&maxKeys=abc", null);
        assertEquals(400, bad.status());
        FmTestFixture.Result badDelimiter = fx.call("GET", "/api/file/objects", "delimiter=|", null);
        assertEquals(400, badDelimiter.status());
    }

    @Test
    @DisplayName("FM-22 name filter: case-insensitive basename contains")
    void nameFilter() throws Exception {
        FmTestFixture.Result result = fx.call("GET", "/api/file/objects", "name=A.JPG", null);
        assertEquals(200, result.status());
        JsonNode body = fx.json(result);
        assertEquals("flat", body.get("mode").asText());
        assertEquals(1, body.get("count").asInt());
        assertEquals("photos/a.jpg", body.get("items").get(0).get("key").asText());
    }

    @Test
    @DisplayName("FM-22 size range + size sort desc")
    void sizeFilterAndSort() throws Exception {
        FmTestFixture.Result result = fx.call("GET", "/api/file/objects", "minSize=100&maxSize=300&sort=size&order=desc", null);
        assertEquals(200, result.status());
        JsonNode items = fx.json(result).get("items");
        assertEquals(3, items.size());
        assertEquals("docs/c.pdf", items.get(0).get("key").asText());
        assertEquals(300, items.get(0).get("size").asInt());
        assertEquals("photos/sub/b.jpg", items.get(1).get("key").asText());
        assertEquals("photos/a.jpg", items.get(2).get("key").asText());
    }

    @Test
    @DisplayName("FM-22 type filter matches file extension")
    void typeFilter() throws Exception {
        FmTestFixture.Result result = fx.call("GET", "/api/file/objects", "type=pdf", null);
        assertEquals(200, result.status());
        JsonNode body = fx.json(result);
        assertEquals(1, body.get("count").asInt());
        assertEquals("docs/c.pdf", body.get("items").get(0).get("key").asText());
    }

    @Test
    @DisplayName("FM-22 time filter: after/before accept ISO instant or date")
    void timeFilter() throws Exception {
        FmTestFixture.Result future = fx.call("GET", "/api/file/objects", "after=2099-01-01", null);
        assertEquals(200, future.status());
        assertEquals(0, fx.json(future).get("count").asInt());
        FmTestFixture.Result past = fx.call("GET", "/api/file/objects", "before=2099-01-01", null);
        assertEquals(200, past.status());
        assertEquals(4, fx.json(past).get("count").asInt());
        FmTestFixture.Result invalid = fx.call("GET", "/api/file/objects", "after=not-a-date", null);
        assertEquals(400, invalid.status());
    }

    @Test
    @DisplayName("FM-22 scan cap reported; invalid sort/order 400")
    void scanMetaAndBadSort() throws Exception {
        FmTestFixture.Result result = fx.call("GET", "/api/file/objects", "name=x", null);
        assertEquals(200, result.status());
        JsonNode scan = fx.json(result).get("scan");
        assertEquals(FmService.SCAN_LIMIT, scan.get("limit").asInt());
        assertEquals(4, scan.get("scanned").asInt());
        FmTestFixture.Result badSort = fx.call("GET", "/api/file/objects", "sort=whatever", null);
        assertEquals(400, badSort.status());
        FmTestFixture.Result badOrder = fx.call("GET", "/api/file/objects", "order=sideways", null);
        assertEquals(400, badOrder.status());
    }

    @Test
    @DisplayName("FM-02 metadata: size/contentType/etag/metadata; 404 missing; 400 traversal")
    void metadataPanel() throws Exception {
        FmTestFixture.Result result = fx.call("GET", "/api/file/object/meta", "key=photos/a.jpg", null);
        assertEquals(200, result.status());
        JsonNode body = fx.json(result);
        assertEquals("photos/a.jpg", body.get("key").asText());
        assertEquals(100, body.get("size").asInt());
        assertEquals("image/jpeg", body.get("contentType").asText());
        assertNotNull(body.get("etag").asText());
        assertNotNull(body.get("lastModified").asText());
        FmTestFixture.Result missing = fx.call("GET", "/api/file/object/meta", "key=photos/nope.jpg", null);
        assertEquals(404, missing.status());
        FmTestFixture.Result traversal = fx.call("GET", "/api/file/object/meta", "key=../secret", null);
        assertEquals(400, traversal.status());
        FmTestFixture.Result noKey = fx.call("GET", "/api/file/object/meta", null, null);
        assertEquals(400, noKey.status());
    }

    @Test
    @DisplayName("FM-01 traversal prefix rejected with 400")
    void traversalPrefixRejected() throws Exception {
        FmTestFixture.Result result = fx.call("GET", "/api/file/objects", "prefix=../etc", null);
        assertEquals(400, result.status());
    }

    @Test
    @DisplayName("unknown profile 404 (FM-G10: not-exist = 404, never 403 leak)")
    void unknownProfileIs404() throws Exception {
        FmTestFixture.Result result = fx.call("GET", "/api/file/objects", "profile=no-such-profile", null);
        assertEquals(404, result.status());
    }
}

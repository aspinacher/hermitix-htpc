package com.bb_docs.hermitix.storage.fm;

import com.fasterxml.jackson.databind.JsonNode;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import java.util.Map;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * FM-14 soft-delete recycle bin + FM-15 restore/purge round trips, incl. Q-FM-9 incremental
 * suffix on restore conflict, double-confirmation gates and delayed purge (expired rows).
 */
class FmTrashEndpointsTest {

    private FmTestFixture fx;

    @BeforeEach
    void setUp() {
        fx = FmTestFixture.start();
        fx.store.seed(FmTestFixture.BUCKET, "photos/a.jpg", 100, "image/jpeg");
        fx.store.seed(FmTestFixture.BUCKET, "photos/b.jpg", 200, "image/jpeg");
    }

    @AfterEach
    void tearDown() {
        if (fx != null) {
            fx.close();
        }
    }

    @Test
    @DisplayName("FM-14 soft delete: object moved to tombstone, original key free, row registered")
    void softDeleteRoundTrip() throws Exception {
        FmTestFixture.Result result = fx.call("DELETE", "/api/file/object", "key=photos/a.jpg", null);
        assertEquals(200, result.status());
        JsonNode body = fx.json(result);
        assertEquals("photos/a.jpg", body.get("key").asText());
        assertEquals(30, body.get("retentionDays").asInt());
        String recycleId = body.get("id").asText();
        // original key freed (SC-05: invisible to other domains), tombstone holds the bytes
        assertFalse(fx.store.has(FmTestFixture.BUCKET, "photos/a.jpg"));
        assertTrue(fx.store.has(FmTestFixture.BUCKET, ".fm-trash/" + recycleId + "/photos/a.jpg"));
        assertEquals(100, fx.store.data(FmTestFixture.BUCKET, ".fm-trash/" + recycleId + "/photos/a.jpg").length);
        // browse no longer shows it
        FmTestFixture.Result list = fx.call("GET", "/api/file/objects", "prefix=photos/&delimiter=none", null);
        assertEquals(1, fx.json(list).get("count").asInt());
        assertEquals("photos/b.jpg", fx.json(list).get("items").get(0).get("key").asText());
    }

    @Test
    @DisplayName("FM-14 soft delete: missing object 404; missing key param 400; traversal 400")
    void softDeleteValidation() throws Exception {
        FmTestFixture.Result missing = fx.call("DELETE", "/api/file/object", "key=photos/nope.jpg", null);
        assertEquals(404, missing.status());
        FmTestFixture.Result noKey = fx.call("DELETE", "/api/file/object", null, null);
        assertEquals(400, noKey.status());
        FmTestFixture.Result traversal = fx.call("DELETE", "/api/file/object", "key=../../etc", null);
        assertEquals(400, traversal.status());
    }

    @Test
    @DisplayName("FM-14 trash listing: entries with deletedAt/purgeAfter, keyPrefix filter")
    void trashListing() throws Exception {
        fx.call("DELETE", "/api/file/object", "key=photos/a.jpg", null);
        fx.call("DELETE", "/api/file/object", "key=photos/b.jpg", null);
        FmTestFixture.Result result = fx.call("GET", "/api/file/recycle", null, null);
        assertEquals(200, result.status());
        JsonNode body = fx.json(result);
        assertEquals(2, body.get("total").asInt());
        assertEquals(30, body.get("retentionDays").asInt());
        JsonNode items = body.get("items");
        assertNotNull(items.get(0).get("deletedAt").asText());
        assertNotNull(items.get(0).get("purgeAfter").asText());
        FmTestFixture.Result filtered = fx.call("GET", "/api/file/recycle", "keyPrefix=photos/a", null);
        assertEquals(1, fx.json(filtered).get("total").asInt());
    }

    @Test
    @DisplayName("FM-15 restore round trip: object back at original key, entry deactivated")
    void restoreRoundTrip() throws Exception {
        FmTestFixture.Result deleted = fx.call("DELETE", "/api/file/object", "key=photos/a.jpg", null);
        String recycleId = fx.json(deleted).get("id").asText();
        FmTestFixture.Result restored = fx.call("POST", "/api/file/restore", null,
                "{\"recycleId\":\"" + recycleId + "\"}");
        assertEquals(200, restored.status());
        JsonNode body = fx.json(restored);
        assertTrue(body.get("restored").asBoolean());
        assertEquals("photos/a.jpg", body.get("key").asText());
        assertFalse(body.get("renamed").asBoolean());
        assertTrue(fx.store.has(FmTestFixture.BUCKET, "photos/a.jpg"));
        assertEquals(100, fx.store.data(FmTestFixture.BUCKET, "photos/a.jpg").length);
        assertFalse(fx.store.has(FmTestFixture.BUCKET, ".fm-trash/" + recycleId + "/photos/a.jpg"),
                "tombstone removed after restore");
        // trash list no longer shows it
        FmTestFixture.Result trash = fx.call("GET", "/api/file/recycle", null, null);
        assertEquals(0, fx.json(trash).get("total").asInt());
    }

    @Test
    @DisplayName("FM-15 restore conflict (Q-FM-9): occupied original key -> incremental suffix restore")
    void restoreConflictSuffix() throws Exception {
        FmTestFixture.Result deleted = fx.call("DELETE", "/api/file/object", "key=photos/a.jpg", null);
        String recycleId = fx.json(deleted).get("id").asText();
        // during the retention window a NEW object takes the original key
        fx.store.seed(FmTestFixture.BUCKET, "photos/a.jpg", 999, "image/jpeg");
        FmTestFixture.Result restored = fx.call("POST", "/api/file/restore", null,
                "{\"recycleId\":\"" + recycleId + "\"}");
        assertEquals(200, restored.status());
        JsonNode body = fx.json(restored);
        assertTrue(body.get("renamed").asBoolean());
        assertEquals("photos/a-1.jpg", body.get("key").asText());
        // the newer object is untouched; the restored one sits at the suffix key
        assertEquals(999, fx.store.data(FmTestFixture.BUCKET, "photos/a.jpg").length);
        assertEquals(100, fx.store.data(FmTestFixture.BUCKET, "photos/a-1.jpg").length);
    }

    @Test
    @DisplayName("FM-15 restore: unknown id 404; tombstone externally removed 404")
    void restoreFailures() throws Exception {
        FmTestFixture.Result unknown = fx.call("POST", "/api/file/restore", null, "{\"recycleId\":\"no-such\"}");
        assertEquals(404, unknown.status());
        FmTestFixture.Result deleted = fx.call("DELETE", "/api/file/object", "key=photos/b.jpg", null);
        String recycleId = fx.json(deleted).get("id").asText();
        // simulate external removal of the tombstone object
        fx.store.delete(FmTestFixture.BUCKET, ".fm-trash/" + recycleId + "/photos/b.jpg");
        FmTestFixture.Result gone = fx.call("POST", "/api/file/restore", null,
                "{\"recycleId\":\"" + recycleId + "\"}");
        assertEquals(404, gone.status());
    }

    @Test
    @DisplayName("FM-15 purge: confirmation gate 400, then tombstone really deleted")
    void purgeConfirmationGate() throws Exception {
        FmTestFixture.Result deleted = fx.call("DELETE", "/api/file/object", "key=photos/a.jpg", null);
        String recycleId = fx.json(deleted).get("id").asText();
        String tombstone = ".fm-trash/" + recycleId + "/photos/a.jpg";
        FmTestFixture.Result unconfirmed = fx.call("POST", "/api/file/purge", null,
                "{\"recycleId\":\"" + recycleId + "\"}");
        assertEquals(400, unconfirmed.status());
        assertTrue(fx.store.has(FmTestFixture.BUCKET, tombstone), "unconfirmed purge must not delete");
        FmTestFixture.Result purged = fx.call("POST", "/api/file/purge", null,
                "{\"recycleId\":\"" + recycleId + "\",\"confirmed\":true}");
        assertEquals(200, purged.status());
        assertTrue(fx.json(purged).get("purged").asBoolean());
        assertFalse(fx.store.has(FmTestFixture.BUCKET, tombstone), "purge deletes the tombstone (real S3 delete)");
        FmTestFixture.Result trash = fx.call("GET", "/api/file/recycle", null, null);
        assertEquals(0, fx.json(trash).get("total").asInt());
    }

    @Test
    @DisplayName("FM-14 empty trash: confirmation gate + purges all active entries")
    void emptyTrash() throws Exception {
        fx.call("DELETE", "/api/file/object", "key=photos/a.jpg", null);
        fx.call("DELETE", "/api/file/object", "key=photos/b.jpg", null);
        FmTestFixture.Result unconfirmed = fx.call("POST", "/api/file/recycle/empty", null, "{}");
        assertEquals(400, unconfirmed.status());
        FmTestFixture.Result emptied = fx.call("POST", "/api/file/recycle/empty", null, "{\"confirmed\":true}");
        assertEquals(200, emptied.status());
        assertEquals(2, fx.json(emptied).get("purgedCount").asInt());
        assertEquals(0, fx.store.objectCount(FmTestFixture.BUCKET), "all tombstones deleted");
    }

    @Test
    @DisplayName("FM-14 delayed purge: expired rows cleaned by purgeExpired (Q-FM-3)")
    void delayedPurgeExpired() throws Exception {
        FmTestFixture.Result deleted = fx.call("DELETE", "/api/file/object", "key=photos/a.jpg", null);
        String recycleId = fx.json(deleted).get("id").asText();
        String tombstone = ".fm-trash/" + recycleId + "/photos/a.jpg";
        // force the row into the past (retention expired)
        String update = "UPDATE fm_recycle SET purge_after = TIMESTAMP '2020-01-01 00:00:00' WHERE id = '"
                + recycleId + "'";
        try (java.sql.Connection connection = fx.data.dataSource().getConnection();
             java.sql.Statement statement = connection.createStatement()) {
            statement.executeUpdate(update);
        }
        Map<String, Object> result = fx.fm.purgeExpired();
        assertEquals(1, result.get("purgedCount"));
        assertFalse(fx.store.has(FmTestFixture.BUCKET, tombstone));
        FmTestFixture.Result trash = fx.call("GET", "/api/file/recycle", null, null);
        assertEquals(0, fx.json(trash).get("total").asInt());
    }

    @Test
    @DisplayName("FM-14 soft delete rollback: source-delete failure keeps object, no row")
    void softDeleteRollback() throws Exception {
        fx.store.deleteFails.put("photos/a.jpg", Boolean.TRUE);
        FmTestFixture.Result result = fx.call("DELETE", "/api/file/object", "key=photos/a.jpg", null);
        assertEquals(500, result.status());
        assertTrue(result.error().getMessage().contains("rolled back"), result.error().getMessage());
        assertTrue(fx.store.has(FmTestFixture.BUCKET, "photos/a.jpg"), "object kept after rollback");
        FmTestFixture.Result trash = fx.call("GET", "/api/file/recycle", null, null);
        assertEquals(0, fx.json(trash).get("total").asInt(), "no recycle row on failed soft delete");
    }
}

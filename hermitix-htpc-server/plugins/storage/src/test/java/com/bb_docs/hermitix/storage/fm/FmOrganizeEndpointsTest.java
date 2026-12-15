package com.bb_docs.hermitix.storage.fm;

import com.fasterxml.jackson.databind.JsonNode;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertTrue;

/** FM-10 rename + FM-11 move + FM-13 prefix creation, incl. copy+delete intermediate-state handling. */
class FmOrganizeEndpointsTest {

    private FmTestFixture fx;

    @BeforeEach
    void setUp() {
        fx = FmTestFixture.start();
        fx.store.seed(FmTestFixture.BUCKET, "photos/a.jpg", 100, "image/jpeg");
        fx.store.seed(FmTestFixture.BUCKET, "photos/b.jpg", 100, "image/jpeg");
        fx.store.seed(FmTestFixture.BUCKET, "docs/keep.txt", 10, "text/plain");
    }

    @AfterEach
    void tearDown() {
        if (fx != null) {
            fx.close();
        }
    }

    @Test
    @DisplayName("FM-10 rename: copy+delete, source gone, target present")
    void renameMovesObject() throws Exception {
        FmTestFixture.Result result = fx.call("POST", "/api/file/rename", null,
                "{\"key\":\"photos/a.jpg\",\"newKey\":\"photos/renamed.jpg\"}");
        assertEquals(200, result.status());
        JsonNode body = fx.json(result);
        assertTrue(body.get("rename").asBoolean());
        assertEquals("photos/a.jpg", body.get("from").asText());
        assertEquals("photos/renamed.jpg", body.get("to").asText());
        assertFalse(fx.store.has(FmTestFixture.BUCKET, "photos/a.jpg"));
        assertTrue(fx.store.has(FmTestFixture.BUCKET, "photos/renamed.jpg"));
        assertEquals(100, fx.store.data(FmTestFixture.BUCKET, "photos/renamed.jpg").length);
    }

    @Test
    @DisplayName("FM-10 rename conflicts: target exists 409, source missing 404, traversal 400")
    void renameConflicts() throws Exception {
        FmTestFixture.Result conflict = fx.call("POST", "/api/file/rename", null,
                "{\"key\":\"photos/a.jpg\",\"newKey\":\"photos/b.jpg\"}");
        assertEquals(409, conflict.status());
        FmTestFixture.Result missing = fx.call("POST", "/api/file/rename", null,
                "{\"key\":\"photos/nope.jpg\",\"newKey\":\"photos/x.jpg\"}");
        assertEquals(404, missing.status());
        FmTestFixture.Result traversal = fx.call("POST", "/api/file/rename", null,
                "{\"key\":\"photos/a.jpg\",\"newKey\":\"../escaped.jpg\"}");
        assertEquals(400, traversal.status());
        FmTestFixture.Result trashTarget = fx.call("POST", "/api/file/rename", null,
                "{\"key\":\"photos/a.jpg\",\"newKey\":\".fm-trash/x.jpg\"}");
        assertEquals(400, trashTarget.status());
        // source untouched after all conflicts
        assertTrue(fx.store.has(FmTestFixture.BUCKET, "photos/a.jpg"));
    }

    @Test
    @DisplayName("FM-10 rename intermediate state: rollback on source-delete failure")
    void renameRollbackOnDeleteFailure() throws Exception {
        // delete of the SOURCE key fails -> copy must be rolled back, 500 reports rollback
        fx.store.deleteFails.put("photos/a.jpg", Boolean.TRUE);
        FmTestFixture.Result result = fx.call("POST", "/api/file/rename", null,
                "{\"key\":\"photos/a.jpg\",\"newKey\":\"photos/renamed.jpg\"}");
        assertEquals(500, result.status());
        assertTrue(result.error().getMessage().contains("rolled back"), result.error().getMessage());
        assertTrue(fx.store.has(FmTestFixture.BUCKET, "photos/a.jpg"), "source kept after rollback");
        assertFalse(fx.store.has(FmTestFixture.BUCKET, "photos/renamed.jpg"), "copy removed by rollback");
    }

    @Test
    @DisplayName("FM-10 rename intermediate state: both keys exist reported when rollback fails too")
    void renameReportsIntermediateState() throws Exception {
        // both source and rollback-target deletes fail -> intermediate state must be reported
        fx.store.deleteFails.put("photos/a.jpg", Boolean.TRUE);
        fx.store.deleteFails.put("photos/renamed.jpg", Boolean.TRUE);
        FmTestFixture.Result result = fx.call("POST", "/api/file/rename", null,
                "{\"key\":\"photos/a.jpg\",\"newKey\":\"photos/renamed.jpg\"}");
        assertEquals(500, result.status());
        String message = result.error().getMessage();
        assertTrue(message.contains("intermediate state"), message);
        assertTrue(message.contains("photos/a.jpg") && message.contains("photos/renamed.jpg"), message);
        assertTrue(fx.store.has(FmTestFixture.BUCKET, "photos/a.jpg"));
        assertTrue(fx.store.has(FmTestFixture.BUCKET, "photos/renamed.jpg"));
    }

    @Test
    @DisplayName("FM-11 move: into another prefix keeps basename")
    void moveIntoPrefix() throws Exception {
        FmTestFixture.Result result = fx.call("POST", "/api/file/move", null,
                "{\"key\":\"photos/a.jpg\",\"targetPrefix\":\"docs/2026\"}");
        assertEquals(200, result.status());
        JsonNode body = fx.json(result);
        assertEquals("docs/2026/a.jpg", body.get("to").asText());
        assertFalse(fx.store.has(FmTestFixture.BUCKET, "photos/a.jpg"));
        assertTrue(fx.store.has(FmTestFixture.BUCKET, "docs/2026/a.jpg"));
    }

    @Test
    @DisplayName("FM-11 move: same prefix 400, target exists 409, empty target 400")
    void moveConflicts() throws Exception {
        FmTestFixture.Result same = fx.call("POST", "/api/file/move", null,
                "{\"key\":\"photos/a.jpg\",\"targetPrefix\":\"photos\"}");
        assertEquals(400, same.status());
        // photos/sub is not an object; moving there creates photos/sub/a.jpg -> success
        FmTestFixture.Result firstToSub = fx.call("POST", "/api/file/move", null,
                "{\"key\":\"photos/a.jpg\",\"targetPrefix\":\"photos/sub\"}");
        assertEquals(200, firstToSub.status());
        assertTrue(fx.store.has(FmTestFixture.BUCKET, "photos/sub/a.jpg"));
        // move b.jpg into a prefix where photos/sub/b.jpg already exists -> 409 collision
        fx.store.seed(FmTestFixture.BUCKET, "photos/sub/b.jpg", 5, "image/jpeg");
        FmTestFixture.Result targetExists = fx.call("POST", "/api/file/move", null,
                "{\"key\":\"photos/b.jpg\",\"targetPrefix\":\"photos/sub\"}");
        assertEquals(409, targetExists.status());
        FmTestFixture.Result emptyTarget = fx.call("POST", "/api/file/move", null,
                "{\"key\":\"photos/a.jpg\",\"targetPrefix\":\"\"}");
        assertEquals(400, emptyTarget.status());
    }

    @Test
    @DisplayName("FM-13 prefix creation: placeholder object, idempotent")
    void prefixCreation() throws Exception {
        FmTestFixture.Result result = fx.call("POST", "/api/file/prefix", null,
                "{\"prefix\":\"albums/2026\"}");
        assertEquals(200, result.status());
        JsonNode body = fx.json(result);
        assertTrue(body.get("created").asBoolean());
        assertEquals("albums/2026/", body.get("key").asText());
        assertTrue(fx.store.has(FmTestFixture.BUCKET, "albums/2026/"));
        assertEquals(0, fx.store.data(FmTestFixture.BUCKET, "albums/2026/").length);
        // idempotent second call
        FmTestFixture.Result again = fx.call("POST", "/api/file/prefix", null,
                "{\"prefix\":\"albums/2026\"}");
        assertEquals(200, again.status());
        assertFalse(fx.json(again).get("created").asBoolean());
        // empty prefix rejected
        FmTestFixture.Result empty = fx.call("POST", "/api/file/prefix", null, "{\"prefix\":\" \"}");
        assertEquals(400, empty.status());
    }

    @Test
    @DisplayName("FM-10/11 missing fields 400; invalid JSON 400")
    void bodyValidation() throws Exception {
        FmTestFixture.Result missing = fx.call("POST", "/api/file/rename", null, "{\"key\":\"photos/a.jpg\"}");
        assertEquals(400, missing.status());
        FmTestFixture.Result badJson = fx.call("POST", "/api/file/move", null, "not json");
        assertEquals(400, badJson.status());
    }
}

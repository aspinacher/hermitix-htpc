package com.bb_docs.hermitix.storage.fm;

import com.fasterxml.jackson.databind.JsonNode;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * FM-19 integration closure (storage-p1 handoff): SC-FM-07 delete protection on softDelete
 * (409 block with ref list / confirmed cascade / direct delete without refs), FM-10/11 ref sync
 * on rename/move (zero staleness on move, intermediate-state report on sync failure) and the
 * FM-02 meta reverse-lookup list. Runs on the storage-domain fixture (V1+V2+V3, refs attached
 * to FmService; same fixture family as FmRefEndpointsTest).
 */
class FmRefProtectionTest {

    private FmTransferRefTestFixture fx;

    @BeforeEach
    void setUp() {
        fx = FmTransferRefTestFixture.start();
        fx.store.seed(FmTransferRefTestFixture.BUCKET, "photos/a.jpg", 100, "image/jpeg");
        fx.store.seed(FmTransferRefTestFixture.BUCKET, "photos/b.jpg", 200, "image/jpeg");
    }

    @AfterEach
    void tearDown() {
        if (fx != null) {
            fx.close();
        }
    }

    private void registerRef(String key, String domain, String entity, String role) throws Exception {
        String rolePart = role == null ? "" : ",\"refRole\":\"" + role + "\"";
        FmTransferRefTestFixture.Result result = fx.call("POST", "/api/file/ref", null,
                "{\"key\":\"" + key + "\",\"refDomain\":\"" + domain
                        + "\",\"refEntityId\":\"" + entity + "\"" + rolePart + "}");
        assertEquals(200, result.status(), result.error() == null ? "" : result.error().getMessage());
    }

    // ---------------------------------------------------------------- SC-FM-07 delete protection

    @Test
    @DisplayName("SC-FM-07: referenced object delete blocked 409 with ref list; zero side effects")
    void deleteProtectionBlocks() throws Exception {
        registerRef("photos/a.jpg", "media", "item-1", "source");
        registerRef("photos/a.jpg", "vision", "item-2", "derived");
        FmTransferRefTestFixture.Result result = fx.call("DELETE", "/api/file/object", "key=photos/a.jpg", null);
        assertEquals(409, result.status());
        String message = result.error().getMessage();
        assertTrue(message.contains("media/item-1:source"), message);
        assertTrue(message.contains("vision/item-2:derived"), message);
        assertTrue(message.contains("confirmed=true"), message);
        // gate fired before the tombstone move: object kept, no trash row, refs intact
        assertTrue(fx.store.has(FmTransferRefTestFixture.BUCKET, "photos/a.jpg"));
        assertEquals(2, fx.store.objectCount(FmTransferRefTestFixture.BUCKET), "no tombstone created");
        FmTransferRefTestFixture.Result trash = fx.call("GET", "/api/file/recycle", null, null);
        assertEquals(0, fx.json(trash).get("total").asInt());
        assertEquals(2, fx.refs.countByKey(null, null, "photos/a.jpg"));
    }

    @Test
    @DisplayName("SC-FM-07: confirmed=true cascade-releases every ref, then soft-deletes")
    void deleteProtectionConfirmedCascade() throws Exception {
        registerRef("photos/a.jpg", "media", "item-1", "source");
        registerRef("photos/a.jpg", "vision", "item-2", "derived");
        FmTransferRefTestFixture.Result result = fx.call("DELETE", "/api/file/object",
                "key=photos/a.jpg&confirmed=true", null);
        assertEquals(200, result.status(), result.error() == null ? "" : result.error().getMessage());
        JsonNode body = fx.json(result);
        assertEquals("photos/a.jpg", body.get("key").asText());
        assertFalse(fx.store.has(FmTransferRefTestFixture.BUCKET, "photos/a.jpg"), "original key freed");
        assertTrue(fx.store.has(FmTransferRefTestFixture.BUCKET,
                ".fm-trash/" + body.get("id").asText() + "/photos/a.jpg"));
        assertEquals(0, fx.refs.countByKey(null, null, "photos/a.jpg"), "cascade released every ref");
        assertEquals(0, fx.refs.listByKey(null, null, "photos/a.jpg").size());
    }

    @Test
    @DisplayName("SC-FM-07: explicit confirmed=false still blocks (same gate as the default)")
    void deleteProtectionExplicitFalseBlocks() throws Exception {
        registerRef("photos/a.jpg", "book", "item-9", null);
        FmTransferRefTestFixture.Result result = fx.call("DELETE", "/api/file/object",
                "key=photos/a.jpg&confirmed=false", null);
        assertEquals(409, result.status());
        assertTrue(fx.store.has(FmTransferRefTestFixture.BUCKET, "photos/a.jpg"));
    }

    @Test
    @DisplayName("SC-FM-07: object without refs deletes directly (no regression on the plain path)")
    void deleteProtectionNoRefsDirect() throws Exception {
        FmTransferRefTestFixture.Result result = fx.call("DELETE", "/api/file/object", "key=photos/b.jpg", null);
        assertEquals(200, result.status());
        assertFalse(fx.store.has(FmTransferRefTestFixture.BUCKET, "photos/b.jpg"));
        FmTransferRefTestFixture.Result trash = fx.call("GET", "/api/file/recycle", null, null);
        assertEquals(1, fx.json(trash).get("total").asInt());
    }

    @Test
    @DisplayName("cascade delete keeps the trash flow intact: restore brings the object back")
    void cascadeDeleteThenRestore() throws Exception {
        registerRef("photos/a.jpg", "media", "item-1", null);
        FmTransferRefTestFixture.Result deleted = fx.call("DELETE", "/api/file/object",
                "key=photos/a.jpg&confirmed=true", null);
        String recycleId = fx.json(deleted).get("id").asText();
        FmTransferRefTestFixture.Result restored = fx.call("POST", "/api/file/restore", null,
                "{\"recycleId\":\"" + recycleId + "\"}");
        assertEquals(200, restored.status());
        assertTrue(fx.store.has(FmTransferRefTestFixture.BUCKET, "photos/a.jpg"));
        assertEquals(100, fx.store.data(FmTransferRefTestFixture.BUCKET, "photos/a.jpg").length);
    }

    // ---------------------------------------------------------------- FM-10/11 ref sync

    @Test
    @DisplayName("FM-10 rename: refs re-keyed to the new key (zero staleness on move)")
    void renameSyncsRefs() throws Exception {
        registerRef("photos/a.jpg", "media", "item-1", "source");
        FmTransferRefTestFixture.Result result = fx.call("POST", "/api/file/rename", null,
                "{\"key\":\"photos/a.jpg\",\"newKey\":\"photos/renamed.jpg\"}");
        assertEquals(200, result.status(), result.error() == null ? "" : result.error().getMessage());
        assertTrue(fx.store.has(FmTransferRefTestFixture.BUCKET, "photos/renamed.jpg"));
        assertFalse(fx.store.has(FmTransferRefTestFixture.BUCKET, "photos/a.jpg"));
        assertEquals(0, fx.refs.countByKey(null, null, "photos/a.jpg"), "old key no longer referenced");
        assertEquals(1, fx.refs.countByKey(null, null, "photos/renamed.jpg"), "ref moved to the new key");
        assertEquals("photos/renamed.jpg",
                fx.refs.listByKey(null, null, "photos/renamed.jpg").get(0).get("key"));
        // forward lookup by entity follows the object to its new key
        assertEquals("photos/renamed.jpg", fx.refs.listByEntity("media", "item-1").get(0).get("key"));
    }

    @Test
    @DisplayName("FM-11 move: refs re-keyed into the target prefix")
    void moveSyncsRefs() throws Exception {
        registerRef("photos/a.jpg", "music", "track-7", "output");
        FmTransferRefTestFixture.Result result = fx.call("POST", "/api/file/move", null,
                "{\"key\":\"photos/a.jpg\",\"targetPrefix\":\"archive/\"}");
        assertEquals(200, result.status(), result.error() == null ? "" : result.error().getMessage());
        assertTrue(fx.store.has(FmTransferRefTestFixture.BUCKET, "archive/a.jpg"));
        assertEquals(1, fx.refs.countByKey(null, null, "archive/a.jpg"));
        assertEquals(0, fx.refs.countByKey(null, null, "photos/a.jpg"));
    }

    @Test
    @DisplayName("FM-10/11: rename/move without refs stays a plain object move (no-op sync)")
    void renameWithoutRefsNoOp() throws Exception {
        FmTransferRefTestFixture.Result result = fx.call("POST", "/api/file/rename", null,
                "{\"key\":\"photos/a.jpg\",\"newKey\":\"photos/renamed.jpg\"}");
        assertEquals(200, result.status());
        assertTrue(fx.store.has(FmTransferRefTestFixture.BUCKET, "photos/renamed.jpg"));
        assertEquals(0, fx.refs.listByKey(null, null, "photos/renamed.jpg").size());
    }

    @Test
    @DisplayName("FM-10 ref sync failure: 500 reports the intermediate state (object at target, refs at source)")
    void refSyncFailureIntermediateState() throws Exception {
        // refs are locator-only: c.jpg may carry a ref without the object existing. Renaming
        // a.jpg -> c.jpg then collides on the unique locator (media/item-1) and the re-key UPDATE
        // fails atomically -> the object move is done, the refs are not.
        registerRef("photos/a.jpg", "media", "item-1", null);
        registerRef("c.jpg", "media", "item-1", null);
        FmTransferRefTestFixture.Result result = fx.call("POST", "/api/file/rename", null,
                "{\"key\":\"photos/a.jpg\",\"newKey\":\"c.jpg\"}");
        assertEquals(500, result.status());
        String message = result.error().getMessage();
        assertTrue(message.contains("ref sync failed"), message);
        assertTrue(message.contains("manual reconciliation"), message);
        assertTrue(fx.store.has(FmTransferRefTestFixture.BUCKET, "c.jpg"), "object moved to the target");
        assertFalse(fx.store.has(FmTransferRefTestFixture.BUCKET, "photos/a.jpg"));
        assertEquals(1, fx.refs.countByKey(null, null, "photos/a.jpg"), "refs left on the source key");
        assertEquals(1, fx.refs.countByKey(null, null, "c.jpg"), "the pre-existing target ref untouched");
    }

    // ---------------------------------------------------------------- FM-02 meta reverse lookup

    @Test
    @DisplayName("FM-02 meta: ref list attached (domain/entity/role) for the object detail panel")
    void metaCarriesRefList() throws Exception {
        registerRef("photos/a.jpg", "media", "item-1", "source");
        registerRef("photos/a.jpg", "learn", "item-2", "derived");
        FmTransferRefTestFixture.Result result = fx.call("GET", "/api/file/object/meta", "key=photos/a.jpg", null);
        assertEquals(200, result.status());
        JsonNode body = fx.json(result);
        assertEquals(2, body.get("refCount").asInt());
        JsonNode refs = body.get("refs");
        assertEquals(2, refs.size());
        assertEquals("media", refs.get(0).get("refDomain").asText());
        assertEquals("item-1", refs.get(0).get("refEntityId").asText());
        assertEquals("source", refs.get(0).get("refRole").asText());
        assertEquals("learn", refs.get(1).get("refDomain").asText());
    }

    @Test
    @DisplayName("FM-02 meta: object without refs reports an empty list (panel shape stays stable)")
    void metaWithoutRefsEmptyList() throws Exception {
        FmTransferRefTestFixture.Result result = fx.call("GET", "/api/file/object/meta", "key=photos/b.jpg", null);
        assertEquals(200, result.status());
        JsonNode body = fx.json(result);
        assertEquals(0, body.get("refCount").asInt());
        assertEquals(0, body.get("refs").size());
    }
}

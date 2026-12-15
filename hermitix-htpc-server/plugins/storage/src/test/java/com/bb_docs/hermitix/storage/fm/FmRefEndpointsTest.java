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
 * FM-19 reference-registry surface (storage-domain batch): locator-only registration
 * (idempotent), SC-FM-07 domain whitelist, source/output/derived roles, reverse lookup by object,
 * forward lookup by domain entity, release, and the countByKey delete-protection hook.
 * Route-registration regression included (17 routes; fm-console 12 not shadowed).
 */
class FmRefEndpointsTest {

    private FmTransferRefTestFixture fx;

    @BeforeEach
    void setUp() {
        fx = FmTransferRefTestFixture.start();
    }

    @AfterEach
    void tearDown() {
        if (fx != null) {
            fx.close();
        }
    }

    private static String refBody(String key, String domain, String entity, String role) {
        String rolePart = role == null ? "" : ",\"refRole\":\"" + role + "\"";
        return "{\"key\":\"" + key + "\",\"refDomain\":\"" + domain
                + "\",\"refEntityId\":\"" + entity + "\"" + rolePart + "}";
    }

    @Test
    @DisplayName("17 routes registered; refs routes reachable, fm-console routes not shadowed")
    void allRoutesRegistered() throws Exception {
        assertEquals(17, fx.router.routeCount(), "FM console 12 + transfer 2 + refs 3");
        fx.store.seed(FmTransferRefTestFixture.BUCKET, "photos/a.jpg", 10, "image/jpeg");
        FmTransferRefTestFixture.Result buckets = fx.call("GET", "/api/file/buckets", null, null);
        assertEquals(200, buckets.status(), "fm-console route must stay reachable");
        FmTransferRefTestFixture.Result refsNoParams = fx.call("GET", "/api/file/refs", null, null);
        assertEquals(400, refsNoParams.status(), "refs route reachable (400 = param validation)");
        FmTransferRefTestFixture.Result wrongMethod = fx.call("GET", "/api/file/ref", null, null);
        assertEquals(405, wrongMethod.status(), "/api/file/ref is POST/DELETE only");
    }

    @Test
    @DisplayName("register ref: created=true, default role source, locator fields echoed")
    void registerRefHappyPath() throws Exception {
        FmTransferRefTestFixture.Result result = fx.call("POST", "/api/file/ref", null,
                refBody("photos/a.jpg", "media", "item-1", null));
        assertEquals(200, result.status(), result.error() == null ? "" : result.error().getMessage());
        JsonNode body = fx.json(result);
        assertTrue(body.get("created").asBoolean());
        assertEquals("source", body.get("refRole").asText());
        assertEquals(FmTransferRefTestFixture.BUCKET, body.get("bucket").asText());
        assertEquals("photos/a.jpg", body.get("key").asText());
        assertEquals(fx.profileId, body.get("profileId").asText());
        assertFalse(body.get("id").asText().isBlank());
    }

    @Test
    @DisplayName("register ref idempotent: same locator again -> created=false, same id")
    void registerRefIdempotent() throws Exception {
        FmTransferRefTestFixture.Result first = fx.call("POST", "/api/file/ref", null,
                refBody("photos/a.jpg", "media", "item-1", null));
        String id = fx.json(first).get("id").asText();
        FmTransferRefTestFixture.Result second = fx.call("POST", "/api/file/ref", null,
                refBody("photos/a.jpg", "media", "item-1", null));
        assertEquals(200, second.status());
        JsonNode body = fx.json(second);
        assertFalse(body.get("created").asBoolean());
        assertEquals(id, body.get("id").asText());
    }

    @Test
    @DisplayName("refRole output accepted; unknown role 400; domain whitelist enforced (case-insensitive)")
    void refRoleAndDomainWhitelist() throws Exception {
        FmTransferRefTestFixture.Result output = fx.call("POST", "/api/file/ref", null,
                refBody("photos/a.jpg", "media", "item-1", "output"));
        assertEquals(200, output.status());
        assertEquals("output", fx.json(output).get("refRole").asText());
        FmTransferRefTestFixture.Result badRole = fx.call("POST", "/api/file/ref", null,
                refBody("photos/a.jpg", "media", "item-2", "latest"));
        assertEquals(400, badRole.status());
        FmTransferRefTestFixture.Result badDomain = fx.call("POST", "/api/file/ref", null,
                refBody("photos/a.jpg", "tiktok", "item-3", null));
        assertEquals(400, badDomain.status());
        FmTransferRefTestFixture.Result upperDomain = fx.call("POST", "/api/file/ref", null,
                refBody("photos/a.jpg", "MEDIA", "item-4", null));
        assertEquals(200, upperDomain.status());
        assertEquals("media", fx.json(upperDomain).get("refDomain").asText());
    }

    @Test
    @DisplayName("register ref: unsafe key / oversized key / oversized entity id -> 400")
    void registerRefValidation() throws Exception {
        FmTransferRefTestFixture.Result traversal = fx.call("POST", "/api/file/ref", null,
                refBody("../evil.jpg", "media", "item-1", null));
        assertEquals(400, traversal.status());
        FmTransferRefTestFixture.Result trashRoot = fx.call("POST", "/api/file/ref", null,
                refBody(".fm-trash/x/y.jpg", "media", "item-1", null));
        assertEquals(400, trashRoot.status());
        String longKey = "a".repeat(501);
        FmTransferRefTestFixture.Result oversizedKey = fx.call("POST", "/api/file/ref", null,
                refBody(longKey, "media", "item-1", null));
        assertEquals(400, oversizedKey.status(), "key beyond the fm_ref 500-byte column limit");
        String longEntity = "e".repeat(65);
        FmTransferRefTestFixture.Result oversizedEntity = fx.call("POST", "/api/file/ref", null,
                refBody("photos/a.jpg", "media", longEntity, null));
        assertEquals(400, oversizedEntity.status());
    }

    @Test
    @DisplayName("refs reverse lookup by key (mode=object) and forward lookup by entity (mode=entity)")
    void refsLookupModes() throws Exception {
        fx.call("POST", "/api/file/ref", null, refBody("photos/a.jpg", "media", "item-1", null));
        fx.call("POST", "/api/file/ref", null, refBody("photos/a.jpg", "vision", "item-2", "derived"));
        FmTransferRefTestFixture.Result byKey = fx.call("GET", "/api/file/refs", "key=photos/a.jpg", null);
        assertEquals(200, byKey.status());
        JsonNode keyBody = fx.json(byKey);
        assertEquals("object", keyBody.get("mode").asText());
        assertEquals(2, keyBody.get("count").asInt());
        FmTransferRefTestFixture.Result byEntity = fx.call("GET", "/api/file/refs",
                "refDomain=media&refEntityId=item-1", null);
        assertEquals(200, byEntity.status());
        JsonNode entityBody = fx.json(byEntity);
        assertEquals("entity", entityBody.get("mode").asText());
        assertEquals(1, entityBody.get("count").asInt());
        assertEquals("photos/a.jpg", entityBody.get("items").get(0).get("key").asText());
    }

    @Test
    @DisplayName("release: removes one locator ref; second release reports released=false")
    void releaseRef() throws Exception {
        fx.call("POST", "/api/file/ref", null, refBody("photos/a.jpg", "media", "item-1", null));
        fx.call("POST", "/api/file/ref", null, refBody("photos/a.jpg", "vision", "item-2", null));
        FmTransferRefTestFixture.Result released = fx.call("DELETE", "/api/file/ref",
                "key=photos/a.jpg&refDomain=media&refEntityId=item-1", null);
        assertEquals(200, released.status());
        assertTrue(fx.json(released).get("released").asBoolean());
        FmTransferRefTestFixture.Result again = fx.call("DELETE", "/api/file/ref",
                "key=photos/a.jpg&refDomain=media&refEntityId=item-1", null);
        assertFalse(fx.json(again).get("released").asBoolean());
        FmTransferRefTestFixture.Result left = fx.call("GET", "/api/file/refs", "key=photos/a.jpg", null);
        assertEquals(1, fx.json(left).get("count").asInt());
    }

    @Test
    @DisplayName("countByKey delete-protection hook reflects active refs")
    void countByKeyHook() throws Exception {
        fx.call("POST", "/api/file/ref", null, refBody("photos/a.jpg", "media", "item-1", null));
        fx.call("POST", "/api/file/ref", null, refBody("photos/a.jpg", "vision", "item-2", null));
        assertEquals(2, fx.refs.countByKey(null, null, "photos/a.jpg"));
        assertEquals(0, fx.refs.countByKey(null, null, "photos/none.jpg"));
    }

    @Test
    @DisplayName("bucket mismatch on register -> 400 (locator bound to the profile bucket)")
    void registerRefBucketMismatch() throws Exception {
        FmTransferRefTestFixture.Result result = fx.call("POST", "/api/file/ref", null,
                "{\"bucket\":\"other\",\"key\":\"photos/a.jpg\",\"refDomain\":\"media\","
                        + "\"refEntityId\":\"item-1\"}");
        assertEquals(400, result.status());
    }
}

package com.bb_docs.hermitix.storage.fm;

import com.fasterxml.jackson.databind.JsonNode;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * FM-07 transfer-credential surface (storage-domain batch): presigned PUT/GET issued through the
 * unified storage S3 SPI (pure local signing, no S3 connection — media PresignPutTest precedent),
 * server-generated keys, 2GB single-PUT cap, TTL clamp, profile-bucket binding, 404 on unknown
 * profile. Route-registration regression included (17 routes; fm-console 12 not shadowed).
 */
class FmTransferEndpointsTest {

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

    @Test
    @DisplayName("17 routes registered; fm-console 12 and the 2 new ones coexist (no shadowing)")
    void allRoutesRegistered() throws Exception {
        assertEquals(17, fx.router.routeCount(), "FM console 12 + transfer 2 + refs 3");
        fx.store.seed(FmTransferRefTestFixture.BUCKET, "photos/a.jpg", 10, "image/jpeg");
        FmTransferRefTestFixture.Result buckets = fx.call("GET", "/api/file/buckets", null, null);
        assertEquals(200, buckets.status(), "fm-console route must stay reachable: " + buckets.status());
        FmTransferRefTestFixture.Result wrongMethod = fx.call("GET", "/api/file/upload-url", null, null);
        assertEquals(405, wrongMethod.status(), "POST-only path must 405 on GET (route registered)");
        FmTransferRefTestFixture.Result wrongMethod2 = fx.call("GET", "/api/file/download-url", null, null);
        assertEquals(405, wrongMethod2.status(), "POST-only path must 405 on GET (route registered)");
    }

    @Test
    @DisplayName("upload-url: server-generated key under prefix + presigned PUT URL (public endpoint, signed)")
    void uploadUrlGeneratesKeyAndSignedUrl() throws Exception {
        FmTransferRefTestFixture.Result result = fx.call("POST", "/api/file/upload-url", null,
                "{\"prefix\":\"uploads/\",\"fileName\":\"movie.mp4\"}");
        assertEquals(200, result.status(), result.error() == null ? "" : result.error().getMessage());
        JsonNode body = fx.json(result);
        String key = body.get("key").asText();
        assertTrue(key.startsWith("uploads/"), "key under requested prefix: " + key);
        assertTrue(key.endsWith("-movie.mp4"), "key keeps the file name tail: " + key);
        String url = body.get("url").asText();
        assertTrue(url.startsWith(FmTransferRefTestFixture.PUBLIC_ENDPOINT + "/"),
                "credential must target the public endpoint: " + url);
        assertTrue(url.contains(key), "URL carries the object key: " + url);
        assertTrue(url.contains("X-Amz-Signature=") || url.contains("X-Amz-Credential="),
                "URL carries the signature: " + url);
        assertEquals("PUT", body.get("method").asText());
        assertEquals(900, body.get("expiresIn").asInt(), "default TTL 900s (config default)");
        assertEquals(FmTransferRefTestFixture.BUCKET, body.get("bucket").asText());
        assertEquals(fx.profileId, body.get("profileId").asText());
    }

    @Test
    @DisplayName("upload-url: explicit key under prefix accepted (retry/renewal re-issues same key)")
    void uploadUrlExplicitKeyRetry() throws Exception {
        FmTransferRefTestFixture.Result first = fx.call("POST", "/api/file/upload-url", null,
                "{\"prefix\":\"uploads/\",\"key\":\"uploads/a.bin\"}");
        assertEquals(200, first.status());
        assertEquals("uploads/a.bin", fx.json(first).get("key").asText());
        FmTransferRefTestFixture.Result again = fx.call("POST", "/api/file/upload-url", null,
                "{\"prefix\":\"uploads/\",\"key\":\"uploads/a.bin\"}");
        assertEquals(200, again.status());
        assertTrue(fx.json(again).get("url").asText().contains("a.bin"),
                "re-requested credential points at the same key");
    }

    @Test
    @DisplayName("upload-url: key outside the requested prefix 400")
    void uploadUrlKeyOutsidePrefixRejected() throws Exception {
        FmTransferRefTestFixture.Result result = fx.call("POST", "/api/file/upload-url", null,
                "{\"prefix\":\"uploads/\",\"key\":\"docs/b.bin\"}");
        assertEquals(400, result.status());
    }

    @Test
    @DisplayName("upload-url: unsafe fileName (traversal / backslash) 400")
    void uploadUrlUnsafeFileNameRejected() throws Exception {
        FmTransferRefTestFixture.Result traversal = fx.call("POST", "/api/file/upload-url", null,
                "{\"prefix\":\"uploads/\",\"fileName\":\"../evil.mp4\"}");
        assertEquals(400, traversal.status());
        FmTransferRefTestFixture.Result backslash = fx.call("POST", "/api/file/upload-url", null,
                "{\"prefix\":\"uploads/\",\"fileName\":\"a\\\\b.mp4\"}");
        assertEquals(400, backslash.status());
    }

    @Test
    @DisplayName("upload-url: over the 2GB single-PUT ceiling 400 (multipart deferred)")
    void uploadUrlRejectsOverTwoGb() throws Exception {
        FmTransferRefTestFixture.Result result = fx.call("POST", "/api/file/upload-url", null,
                "{\"prefix\":\"uploads/\",\"fileName\":\"big.bin\",\"fileSize\":"
                        + (2L * 1024 * 1024 * 1024 + 1) + "}");
        assertEquals(400, result.status());
    }

    @Test
    @DisplayName("upload-url: missing prefix 400; bucket mismatch 400; unknown profile 404")
    void uploadUrlValidationScopes() throws Exception {
        FmTransferRefTestFixture.Result noPrefix = fx.call("POST", "/api/file/upload-url", null,
                "{\"fileName\":\"x.bin\"}");
        assertEquals(400, noPrefix.status());
        FmTransferRefTestFixture.Result wrongBucket = fx.call("POST", "/api/file/upload-url", null,
                "{\"bucket\":\"other\",\"prefix\":\"uploads/\"}");
        assertEquals(400, wrongBucket.status());
        FmTransferRefTestFixture.Result unknownProfile = fx.call("POST", "/api/file/upload-url", null,
                "{\"profile\":\"no-such-profile\",\"prefix\":\"uploads/\"}");
        assertEquals(404, unknownProfile.status());
    }

    @Test
    @DisplayName("download-url: presigned GET URL (public endpoint, signed, Range-friendly)")
    void downloadUrlPresigns() throws Exception {
        fx.store.seed(FmTransferRefTestFixture.BUCKET, "photos/a.jpg", 10, "image/jpeg");
        FmTransferRefTestFixture.Result result = fx.call("POST", "/api/file/download-url", null,
                "{\"key\":\"photos/a.jpg\"}");
        assertEquals(200, result.status(), result.error() == null ? "" : result.error().getMessage());
        JsonNode body = fx.json(result);
        String url = body.get("url").asText();
        assertTrue(url.startsWith(FmTransferRefTestFixture.PUBLIC_ENDPOINT + "/"),
                "credential must target the public endpoint: " + url);
        assertTrue(url.contains("photos/a.jpg"), "URL carries the object key: " + url);
        assertTrue(url.contains("X-Amz-Signature=") || url.contains("X-Amz-Credential="),
                "URL carries the signature: " + url);
        assertEquals("GET", body.get("method").asText());
        assertEquals(900, body.get("expiresIn").asInt());
    }

    @Test
    @DisplayName("download-url: missing key 400; trash-root key 400 (tombstones not downloadable)")
    void downloadUrlValidation() throws Exception {
        FmTransferRefTestFixture.Result missing = fx.call("POST", "/api/file/download-url", null, "{}");
        assertEquals(400, missing.status());
        FmTransferRefTestFixture.Result trash = fx.call("POST", "/api/file/download-url", null,
                "{\"key\":\".fm-trash/abc/photos/a.jpg\"}");
        assertEquals(400, trash.status());
    }

    @Test
    @DisplayName("TTL clamp: [1, 900] per FM doc section 7 NFR (config can lower, never raise)")
    void ttlClamp() {
        assertEquals(1, FmTransferService.clampTtl(0));
        assertEquals(1, FmTransferService.clampTtl(-5));
        assertEquals(600, FmTransferService.clampTtl(600));
        assertEquals(900, FmTransferService.clampTtl(900));
        assertEquals(900, FmTransferService.clampTtl(901));
        assertEquals(900, FmTransferService.clampTtl(Long.MAX_VALUE));
    }
}

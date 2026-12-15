package com.bb_docs.hermitix.storage.fm;

import com.bb_docs.hermitix.server.api.http.ApiException;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

/** FM key/prefix validation: traversal + injection rejection (FM doc §7 security) + helper math. */
class FmKeysTest {

    @Test
    @DisplayName("valid keys and prefixes pass; prefix normalization appends trailing slash")
    void validKeysAndPrefixes() {
        assertEquals("photos/a.jpg", FmKeys.requireKey(" photos/a.jpg ", "key"));
        assertEquals("a/b/c/d.txt", FmKeys.requireKey("a/b/c/d.txt", "key"));
        assertEquals("photos/", FmKeys.requirePrefix("photos", "prefix"));
        assertEquals("photos/", FmKeys.requirePrefix("photos/", "prefix"));
        assertEquals("", FmKeys.requirePrefix("", "prefix"));
        assertEquals("", FmKeys.requirePrefix(null, "prefix"));
    }

    @Test
    @DisplayName("traversal and absolute paths rejected with 400")
    void traversalRejected() {
        assertBadRequest("../secret.txt");
        assertBadRequest("photos/../../etc/passwd");
        assertBadRequest("a/./b");
        assertBadRequest("/absolute/key");
        assertBadRequest("back\\slash.txt");
        assertBadRequest("bad\u0000key");
        assertBadRequest("photos//double.txt");
    }

    @Test
    @DisplayName("reserved trash root rejected for user keys and prefixes")
    void trashRootReserved() {
        assertBadRequest(".fm-trash/abc/x.jpg");
        ApiException failure = assertThrows(ApiException.class, () -> FmKeys.requirePrefix(".fm-trash/x", "prefix"));
        assertEquals(400, failure.httpStatus());
        assertTrue(FmKeys.isTrashKey(".fm-trash/abc/x.jpg"));
        assertFalse(FmKeys.isTrashKey("photos/x.jpg"));
    }

    @Test
    @DisplayName("keys ending with slash rejected (prefix creation path only)")
    void trailingSlashKeysRejected() {
        assertBadRequest("photos/");
        assertBadRequest("");
        assertBadRequest("   ");
    }

    @Test
    @DisplayName("oversized keys rejected (S3 1024-byte limit)")
    void oversizedRejected() {
        assertBadRequest("a".repeat(1025));
    }

    @Test
    @DisplayName("suffix/extension/parent helpers behave (Q-FM-9 basis)")
    void helperMath() {
        assertEquals("photos/photo-1.jpg", FmKeys.withSuffix("photos/photo.jpg", 1));
        assertEquals("dir/a.tar-1.gz", FmKeys.withSuffix("dir/a.tar.gz", 1));
        assertEquals("photo-1", FmKeys.withSuffix("photo", 1));
        assertEquals("jpg", FmKeys.extension("a/b/photo.JPG"));
        assertEquals("", FmKeys.extension("noext"));
        assertEquals("photos/", FmKeys.parentPrefix("photos/a.jpg"));
        assertEquals("", FmKeys.parentPrefix("root.jpg"));
        assertEquals("a.jpg", FmKeys.baseName("photos/a.jpg"));
        assertEquals(".fm-trash/r1/photos/a.jpg", FmKeys.trashKey("r1", "photos/a.jpg"));
    }

    private static void assertBadRequest(String key) {
        ApiException failure = assertThrows(ApiException.class, () -> FmKeys.requireKey(key, "key"));
        assertEquals(400, failure.httpStatus(), "traversal/unsafe keys must be 400: " + key);
    }
}

package com.bb_docs.hermitix.storage.fm;

import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import static org.junit.jupiter.api.Assertions.assertEquals;

/**
 * Route-registration regression (media/book batch precedent): all 12 FM routes must be reachable
 * under first-match-wins dispatch, unknown /api/file/** must 404, wrong method must 405.
 * FM routes are all static segments (no {var} — S3 keys travel as query/body params), so this
 * guards future additions from shadowing each other.
 */
class FmRouteOrderTest {

    private FmTestFixture fx;

    @BeforeEach
    void setUp() {
        fx = FmTestFixture.start();
    }

    @AfterEach
    void tearDown() {
        if (fx != null) {
            fx.close();
        }
    }

    private static final String[][] ROUTES = {
            {"GET", "/api/file/buckets", null},
            {"GET", "/api/file/objects", null},
            {"GET", "/api/file/object/meta", "key=photos/a.jpg"},
            {"POST", "/api/file/rename", null},
            {"POST", "/api/file/move", null},
            {"POST", "/api/file/prefix", null},
            {"DELETE", "/api/file/object", "key=photos/a.jpg"},
            {"GET", "/api/file/recycle", null},
            {"POST", "/api/file/restore", null},
            {"POST", "/api/file/purge", null},
            {"POST", "/api/file/recycle/empty", null},
            {"GET", "/api/file/usage", null}
    };

    @Test
    @DisplayName("all 12 FM routes registered and dispatchable (none shadowed)")
    void allRoutesReachable() throws Exception {
        assertEquals(12, fx.router.routeCount(), "FM registers exactly 12 routes");
        fx.store.seed(FmTestFixture.BUCKET, "photos/a.jpg", 10, "image/jpeg");
        for (String[] route : ROUTES) {
            String body = route[2] == null ? null : "{}";
            FmTestFixture.Result result = fx.call(route[0], route[1], route[2], body);
            assertTrue404and405(result, route[0] + " " + route[1]);
        }
    }

    private static void assertTrue404and405(FmTestFixture.Result result, String label) {
        org.junit.jupiter.api.Assertions.assertTrue(result.status() != 404 && result.status() != 405,
                "route must be reachable (not 404/405): " + label + " -> " + result.status());
    }

    @Test
    @DisplayName("unknown /api/file/** path 404")
    void unknownPathIs404() {
        FmTestFixture.Result result;
        try {
            result = fx.call("GET", "/api/file/no-such-resource", null, null);
            org.junit.jupiter.api.Assertions.assertEquals(404, result.status());
        } catch (Exception failure) {
            throw new RuntimeException(failure);
        }
    }

    @Test
    @DisplayName("wrong method on a known path 405 (recycle GET vs restore POST distinct)")
    void wrongMethodIs405() throws Exception {
        FmTestFixture.Result result = fx.call("POST", "/api/file/buckets", null, null);
        assertEquals(405, result.status());
        FmTestFixture.Result getOnPost = fx.call("GET", "/api/file/purge", null, null);
        assertEquals(405, getOnPost.status());
    }
}

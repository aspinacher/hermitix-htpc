package com.bb_docs.hermitix.storage.fm;

import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * FM permission surface: every /api/file/** route is admin-only (storage profiles precedent).
 * adminGuard is driven directly (the test router does not execute middleware): admin passes,
 * non-admin 403, missing principal 403, bad token 401 from the auth guard.
 */
class FmPermissionTest {

    /** Runs adminGuard; returns true when the continuation (handler slot) was reached. */
    private static boolean guardReached(FmTestContext ctx, String method, String path) throws Exception {
        boolean[] reached = {false};
        FmTestExchange exchange = new FmTestExchange(method, path, null, null);
        FmEndpoints.adminGuard(ctx).handle(exchange, chain -> reached[0] = true);
        return reached[0];
    }

    @Test
    @DisplayName("admin principal passes the guard and reaches the handler slot")
    void adminPasses() throws Exception {
        FmTestAuthService auth = new FmTestAuthService();
        auth.withPrincipal(FmTestAuthService.admin("root"));
        FmTestContext ctx = new FmTestContext(auth);
        assertTrue(guardReached(ctx, "GET", "/api/file/objects"), "admin must reach the route handler");
    }

    @Test
    @DisplayName("non-admin principal rejected with 403")
    void nonAdminForbidden() {
        FmTestAuthService auth = new FmTestAuthService();
        auth.withPrincipal(FmTestAuthService.user("kid"));
        FmTestContext ctx = new FmTestContext(auth);
        ApiException failure = assertThrows(ApiException.class,
                () -> guardReached(ctx, "GET", "/api/file/objects"));
        assertEquals(ErrorCode.FORBIDDEN, failure.code());
        assertEquals(403, failure.httpStatus());
    }

    @Test
    @DisplayName("missing principal rejected with 403 (guard passed but no bound principal)")
    void missingPrincipalForbidden() {
        FmTestAuthService auth = new FmTestAuthService();
        // no principal configured -> current() null
        FmTestContext ctx = new FmTestContext(auth);
        ApiException failure = assertThrows(ApiException.class,
                () -> guardReached(ctx, "GET", "/api/file/usage"));
        assertEquals(403, failure.httpStatus());
    }

    @Test
    @DisplayName("bad token rejected with 401 before the role check")
    void badTokenUnauthorized() {
        FmTestAuthService auth = new FmTestAuthService();
        auth.withGuard(FmTestAuthService.Guard.UNAUTHORIZED);
        auth.withPrincipal(FmTestAuthService.admin("root"));
        FmTestContext ctx = new FmTestContext(auth);
        ApiException failure = assertThrows(ApiException.class,
                () -> guardReached(ctx, "DELETE", "/api/file/object"));
        assertEquals(ErrorCode.UNAUTHORIZED, failure.code());
        assertEquals(401, failure.httpStatus());
    }
}

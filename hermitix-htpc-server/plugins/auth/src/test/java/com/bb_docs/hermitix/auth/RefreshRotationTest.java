package com.bb_docs.hermitix.auth;

import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import com.bb_docs.hermitix.server.api.security.Principal;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

/** FP-C11 refresh 单次轮换：刷新即吊销旧 refresh（旧 refresh 复用即拒）。 */
class RefreshRotationTest {

    private H2DataSupport.TestDataAccess data;
    private AuthServiceImpl auth;

    @BeforeEach
    void setUp() {
        data = H2DataSupport.migrated(H2DataSupport.uniqueTag());
        auth = AuthTestSupport.service(data);
        auth.register("alice", "passw0rd123", null, "test-ip-" + System.nanoTime());
    }

    @AfterEach
    void tearDown() {
        AuthTestSupport.close(data);
    }

    @Test
    @DisplayName("refresh 轮换：新 refresh 可用且新 access 可过 authenticate")
    void rotateIssuesUsableTokens() {
        AuthServiceImpl.AuthTokens first = auth.login("alice", "passw0rd123", "pc-1", false, "test-ip-" + System.nanoTime());
        AuthServiceImpl.AuthTokens second = auth.refresh(first.refresh());
        assertNotNull(second.access());
        assertTrue(!second.access().equals(first.access()));
        Principal principal = auth.authenticate(second.access());
        assertEquals("1", principal.userId());
    }

    @Test
    @DisplayName("旧 refresh 二次使用即拒（单次轮换，401）")
    void oldRefreshRejected() {
        AuthServiceImpl.AuthTokens first = auth.login("alice", "passw0rd123", "pc-1", false, "test-ip-" + System.nanoTime());
        auth.refresh(first.refresh());
        ApiException failure = assertThrows(ApiException.class, () -> auth.refresh(first.refresh()));
        assertEquals(ErrorCode.UNAUTHORIZED, failure.code());
        assertTrue(failure.getMessage().contains("单次轮换") || failure.getMessage().contains("refresh"));
    }

    @Test
    @DisplayName("伪造/未知 refresh 即拒（401）")
    void unknownRefreshRejected() {
        ApiException failure = assertThrows(ApiException.class, () -> auth.refresh("deadbeef-dead-beef"));
        assertEquals(ErrorCode.UNAUTHORIZED, failure.code());
    }
}

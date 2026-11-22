package com.bb_docs.hermitix.auth;

import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import com.bb_docs.hermitix.server.api.security.Principal;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import java.time.Instant;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

/** FP-C12 扫码配对：hermitix://pair/{id}/expires_in=60；pending→bind→bound 发 token；过期 410；重复绑定冲突。 */
class PairFlowTest {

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
    @DisplayName("create→poll(pending)→bind→poll(bound 含 token)；再次绑定冲突；token 可 authenticate")
    void pairBindIssuesTokens() {
        AuthServiceImpl.PairCreated created = auth.createPair("10.1.2.3");
        assertEquals("hermitix://pair/" + created.pairId() + "/expires_in=60", created.qrData());

        AuthServiceImpl.PairStatus pending = auth.pollPair(created.pairId());
        assertEquals("pending", pending.status());

        AuthServiceImpl.AuthTokens tokens = auth.bindPair(created.pairId(), "1");
        assertNotNull(tokens.access());
        Principal principal = auth.authenticate(tokens.access());
        assertEquals("alice", principal.username());
        assertEquals("pair", principal.deviceId());

        AuthServiceImpl.PairStatus bound = auth.pollPair(created.pairId());
        assertEquals("bound", bound.status());
        assertEquals(tokens.access(), bound.access());
        assertEquals(tokens.refresh(), bound.refresh());

        ApiException again = assertThrows(ApiException.class, () -> auth.bindPair(created.pairId(), "1"));
        assertEquals(ErrorCode.CONFLICT, again.code());
    }

    @Test
    @DisplayName("过期配对轮询 410 GONE 且状态置 expired")
    void expiredPairReturnsGone() {
        AuthServiceImpl.PairCreated created = auth.createPair("10.1.2.3");
        // 直接置过去 expires_at（等价于时间流逝，避免测试 sleep）
        try (var st = data.dataSource().getConnection().createStatement()) {
            st.executeUpdate("UPDATE auth_pairs SET expires_at = CURRENT_TIMESTAMP - INTERVAL '1' SECOND WHERE id = '"
                    + created.pairId() + "'");
        } catch (Exception failure) {
            throw new IllegalStateException(failure);
        }
        ApiException failure = assertThrows(ApiException.class, () -> auth.pollPair(created.pairId()));
        assertEquals(ErrorCode.GONE, failure.code());
        assertTrue(failure.getMessage().contains("过期"));
    }

    @Test
    @DisplayName("未知 pair id 轮询 404")
    void unknownPairNotFound() {
        ApiException failure = assertThrows(ApiException.class, () -> auth.pollPair("no-such-pair"));
        assertEquals(ErrorCode.NOT_FOUND, failure.code());
    }
}

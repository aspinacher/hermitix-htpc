package com.bb_docs.hermitix.auth;

import com.bb_docs.hermitix.auth.mapper.RevokedTokenMapper;
import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

/** FP-C11 登出吊销：DB 撤销表（revoked_tokens）立拒未过期 access；refresh 同会话失效。修 S1 两个吊销缺陷。 */
class LogoutRevocationTest {

    private H2DataSupport.TestDataAccess data;
    private AuthServiceImpl auth;

    @BeforeEach
    void setUp() {
        data = H2DataSupport.migrated(H2DataSupport.uniqueTag());
        auth = AuthTestSupport.service(data);
        auth.register("alice", "passw0rd123", null, "logout-test-ip");
    }

    @AfterEach
    void tearDown() {
        AuthTestSupport.close(data);
    }

    @Test
    @DisplayName("logout 后：access 被撤销表拒（401）、refresh 失效（401）、撤销表有行")
    void logoutRevokesAccessAndRefresh() {
        AuthServiceImpl.AuthTokens tokens = auth.login("alice", "passw0rd123", "pc-1", false, "logout-test-ip");
        auth.authenticate(tokens.access());
        auth.logout(tokens.access());

        ApiException accessFailure = assertThrows(ApiException.class, () -> auth.authenticate(tokens.access()));
        assertEquals(ErrorCode.UNAUTHORIZED, accessFailure.code());
        assertTrue(accessFailure.getMessage().contains("吊销"));

        ApiException refreshFailure = assertThrows(ApiException.class, () -> auth.refresh(tokens.refresh()));
        assertEquals(ErrorCode.UNAUTHORIZED, refreshFailure.code());

        assertEquals(1L, data.mapper(RevokedTokenMapper.class).countRevoked());
    }
}

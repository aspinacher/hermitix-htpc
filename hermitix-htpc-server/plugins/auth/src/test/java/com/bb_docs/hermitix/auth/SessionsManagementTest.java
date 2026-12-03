package com.bb_docs.hermitix.auth;

import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import com.bb_docs.hermitix.server.api.security.Principal;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import java.util.List;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

/** FP-C14 会话/设备：列表 + 单设备踢下线（refresh 失效）+ 当前会话可继续。 */
class SessionsManagementTest {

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
    @DisplayName("两设备登录 → sessions 列出两条；删一条后该设备 refresh 失效、另一设备仍可用")
    void listAndRevokeSingleSession() {
        AuthServiceImpl.AuthTokens phone = auth.login("alice", "passw0rd123", "phone", false, "test-ip-" + System.nanoTime());
        AuthServiceImpl.AuthTokens tv = auth.login("alice", "passw0rd123", "tv", false, "test-ip-" + System.nanoTime());

        List<AuthServiceImpl.SessionView> sessions = auth.sessions("1");
        assertEquals(2, sessions.size());
        assertTrue(sessions.stream().allMatch(AuthServiceImpl.SessionView::active));

        String phoneSession = sessions.stream()
                .filter(s -> "phone".equals(s.device()))
                .map(AuthServiceImpl.SessionView::id)
                .findFirst()
                .orElseThrow();

        assertTrue(auth.revokeSession("1", phoneSession));
        assertFalse(auth.revokeSession("1", phoneSession), "二次吊销返回 false（handler 转 404）");

        ApiException killed = assertThrows(ApiException.class, () -> auth.refresh(phone.refresh()));
        assertEquals(ErrorCode.UNAUTHORIZED, killed.code());

        // tv 会话不受影响
        AuthServiceImpl.AuthTokens rotated = auth.refresh(tv.refresh());
        Principal principal = auth.authenticate(rotated.access());
        assertEquals("alice", principal.username());
    }

    @Test
    @DisplayName("不能吊销他人会话（user_id 隔离）")
    void cannotRevokeOthersSession() {
        // Q2：bob 由 alice（首用户=admin）授权创建
        Principal alice = auth.authenticate(auth.login("alice", "passw0rd123", "alice-pc", false, "test-ip-" + System.nanoTime()).access());
        AuthTestSupport.registerAuthorized(auth, alice, "bob", "passw0rd456", "test-ip-" + System.nanoTime());
        AuthServiceImpl.AuthTokens bobTokens = auth.login("bob", "passw0rd456", "bob-pc", false, "test-ip-" + System.nanoTime());
        java.util.List<AuthServiceImpl.SessionView> bobSessions = auth.sessions("2");
        assertEquals(1, bobSessions.size());
        assertFalse(auth.revokeSession("1", bobSessions.get(0).id()));
        auth.authenticate(bobTokens.access());
    }
}

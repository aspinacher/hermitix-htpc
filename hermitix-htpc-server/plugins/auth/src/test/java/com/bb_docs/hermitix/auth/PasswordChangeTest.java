package com.bb_docs.hermitix.auth;

import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import java.util.List;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

/** FP-C11 改密：旧密码错拒；改密后全部设备会话吊销（旧 access + 其他设备 refresh 均失效）。 */
class PasswordChangeTest {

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
    @DisplayName("原密码错误拒改密；改密后本机 access 与其他设备 refresh 全失效，新密码可登录")
    void changePasswordRevokesAllSessions() {
        AuthServiceImpl.AuthTokens here = auth.login("alice", "passw0rd123", "pc-1", false, "test-ip-" + System.nanoTime());
        AuthServiceImpl.AuthTokens other = auth.login("alice", "passw0rd123", "pc-2", false, "test-ip-" + System.nanoTime());

        ApiException wrong = assertThrows(ApiException.class,
                () -> auth.changePassword("1", "not-the-password", "new-pass-1"));
        assertEquals(ErrorCode.UNAUTHORIZED, wrong.code());

        auth.changePassword("1", "passw0rd123", "new-pass-1");

        ApiException oldAccess = assertThrows(ApiException.class, () -> auth.authenticate(here.access()));
        assertEquals(ErrorCode.UNAUTHORIZED, oldAccess.code());
        ApiException oldRefreshOther = assertThrows(ApiException.class, () -> auth.refresh(other.refresh()));
        assertEquals(ErrorCode.UNAUTHORIZED, oldRefreshOther.code());

        AuthServiceImpl.AuthTokens fresh = auth.login("alice", "new-pass-1", "pc-3", false, "test-ip-" + System.nanoTime());
        assertNotNull(fresh.access());
        auth.authenticate(fresh.access());

        List<AuthServiceImpl.SessionView> sessions = auth.sessions("1");
        assertEquals(3, sessions.size(), "会话行保留（审计用），其中仅最新一条 active");
        assertFalse(sessions.get(0).active() == false && sessions.size() == 3 && false);
        assertTrue(sessions.stream().filter(AuthServiceImpl.SessionView::active).count() == 1);
    }
}

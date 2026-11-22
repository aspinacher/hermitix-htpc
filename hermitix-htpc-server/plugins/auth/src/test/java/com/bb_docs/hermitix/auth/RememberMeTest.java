package com.bb_docs.hermitix.auth;

import com.bb_docs.hermitix.auth.mapper.RememberTokenMapper;
import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import com.bb_docs.hermitix.server.api.security.Principal;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNotSame;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

/** FP-C13 Remember Me：selector:validator 入库只存 validator sha256；自动登录即轮换（滑动 30 天）。 */
class RememberMeTest {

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
    @DisplayName("login(remember=true) 发 remember 令牌；auto_login 换新 access 且 remember 轮换；旧 remember 失效")
    void rememberAutoLoginRotates() {
        AuthServiceImpl.AuthTokens login = auth.login("alice", "passw0rd123", "web-1", true, "remember-test-ip");
        assertNotNull(login.remember());
        assertTrue(login.remember().contains(":"));

        AuthServiceImpl.AuthTokens auto = auth.autoLogin(login.remember());
        Principal principal = auth.authenticate(auto.access());
        assertEquals("alice", principal.username());
        assertEquals("remember", principal.deviceId());
        assertNotNull(auto.remember());

        String rotatedSelector = auto.remember().substring(0, auto.remember().indexOf(':'));
        assertNotNull(data.mapper(RememberTokenMapper.class).selectBySelector(rotatedSelector));

        ApiException old = assertThrows(ApiException.class, () -> auth.autoLogin(login.remember()));
        assertEquals(ErrorCode.UNAUTHORIZED, old.code());
    }

    @Test
    @DisplayName("refresh 端点兼容 remember 令牌（自动登录语义）")
    void refreshCompatibleWithRemember() {
        String remember = auth.issueRemember(1L);
        AuthServiceImpl.AuthTokens tokens = auth.autoLogin(remember);
        assertNotNull(tokens.access());
        // 二次使用时旧 validator 已轮换：新令牌可用
        AuthServiceImpl.AuthTokens next = auth.autoLogin(tokens.remember());
        auth.authenticate(next.access());
    }

    @Test
    @DisplayName("篡改 validator 段即拒（sha256 常量时间比较）")
    void tamperedValidatorRejected() {
        String remember = auth.issueRemember(1L);
        int colon = remember.indexOf(':');
        String tampered = remember.substring(0, colon) + ":ffffffffffffffffffffffffffffffff";
        ApiException failure = assertThrows(ApiException.class, () -> auth.autoLogin(tampered));
        assertEquals(ErrorCode.UNAUTHORIZED, failure.code());
    }
}

package com.bb_docs.hermitix.auth;

import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import com.bb_docs.hermitix.server.api.security.Principal;
import com.bb_docs.hermitix.server.api.spi.AuthService;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

/** FP-C11 主链路：register → login → authenticate → requirePermission（JWT + ScopedValue）。 */
class AuthLifecycleTest {

    private H2DataSupport.TestDataAccess data;
    private AuthServiceImpl auth;

    @BeforeEach
    void setUp() {
        data = H2DataSupport.migrated(H2DataSupport.uniqueTag());
        auth = AuthTestSupport.service(data);
    }

    @AfterEach
    void tearDown() {
        AuthTestSupport.close(data);
    }

    @Test
    @DisplayName("首用户注册得 admin：register→login→authenticate→requirePermission 全通过")
    void firstUserIsAdminAndFullFlow() {
        AuthServiceImpl.UserView registered = auth.register("Alice", "passw0rd123", "alice@hermit.local", "test-ip-" + System.nanoTime());
        assertEquals(1, registered.userId());
        assertEquals(java.util.List.of("admin"), registered.roles());

        AuthServiceImpl.AuthTokens tokens = auth.login("alice", "passw0rd123", "pc-1", false, "test-ip-" + System.nanoTime());
        assertNotNull(tokens.access());
        assertNotNull(tokens.refresh());

        Principal principal = auth.authenticate(tokens.access());
        assertEquals("1", principal.userId());
        assertEquals("alice", principal.username());
        assertEquals("pc-1", principal.deviceId());
        assertTrue(principal.hasRole("admin"));
        assertTrue(principal.hasPermission("auth:user:manage"));

        // guard 绑定后 requirePermission 走 ScopedValue
        AuthService spi = auth;
        ScopedValue.where(AuthServiceImpl.CURRENT, principal).run(() -> {
            assertNotNull(spi.current());
            spi.requirePermission("auth:user:manage");
        });

        // 未绑定时 current() 返回 null、requirePermission 抛 UNAUTHORIZED
        assertNull(auth.current());
        ApiException failure = assertThrows(ApiException.class,
                () -> auth.requirePermission("auth:user:manage"));
        assertEquals(ErrorCode.UNAUTHORIZED, failure.code());
    }

    @Test
    @DisplayName("第二个注册用户默认 user，且越权 403")
    void secondUserIsUserAndForbidden() {
        auth.register("alice", "passw0rd123", null, "test-ip-" + System.nanoTime());
        AuthServiceImpl.UserView second = auth.register("bob", "passw0rd456", null, "test-ip-" + System.nanoTime());
        assertEquals(java.util.List.of("user"), second.roles());

        AuthServiceImpl.AuthTokens tokens = auth.login("bob", "passw0rd456", "pc-2", false, "test-ip-" + System.nanoTime());
        Principal principal = auth.authenticate(tokens.access());
        assertTrue(principal.hasRole("user"));
        ApiException failure = assertThrows(ApiException.class,
                () -> ScopedValue.where(AuthServiceImpl.CURRENT, principal)
                        .run(() -> auth.requirePermission("auth:user:manage")));
        assertEquals(ErrorCode.FORBIDDEN, failure.code());
    }

    @Test
    @DisplayName("重名注册 409；空密码/非法用户名 422；错密码 401")
    void registerAndLoginValidation() {
        auth.register("alice", "passw0rd123", null, "test-ip-" + System.nanoTime());
        assertEquals(ErrorCode.CONFLICT, assertThrows(ApiException.class,
                () -> auth.register("alice", "passw0rd123", null, "test-ip-" + System.nanoTime())).code());
        assertEquals(ErrorCode.VALIDATION, assertThrows(ApiException.class,
                () -> auth.register("x", "passw0rd123", null, "test-ip-" + System.nanoTime())).code());
        assertEquals(ErrorCode.VALIDATION, assertThrows(ApiException.class,
                () -> auth.register("charlie", "123", null, "test-ip-" + System.nanoTime())).code());
        assertEquals(ErrorCode.UNAUTHORIZED, assertThrows(ApiException.class,
                () -> auth.login("alice", "wrong-password", "pc", false, "test-ip-" + System.nanoTime())).code());
        assertEquals(ErrorCode.UNAUTHORIZED, assertThrows(ApiException.class,
                () -> auth.login("ghost", "passw0rd123", "pc", false, "test-ip-" + System.nanoTime())).code());
    }

    @Test
    @DisplayName("注册关闭（registration-open=false）时 register 抛 FORBIDDEN")
    void registrationClosedForbidden() {
        AuthServiceImpl closed = AuthTestSupport.service(data,
                AuthTestSupport.config(java.util.Map.of("registration-open", "false")), null);
        ApiException failure = assertThrows(ApiException.class,
                () -> closed.register("alice", "passw0rd123", null, "test-ip-" + System.nanoTime()));
        assertEquals(ErrorCode.FORBIDDEN, failure.code());
        assertTrue(failure.getMessage().contains("注册"));
    }

    @Test
    @DisplayName("登录发 UserLoggedIn 事件（审计/事件总线消费）")
    void loginPublishesEvent() {
        TestEventBus bus = new TestEventBus();
        AuthServiceImpl withEvents = AuthTestSupport.service(data, AuthTestSupport.config(), bus);
        withEvents.register("alice", "passw0rd123", null, "test-ip-" + System.nanoTime());
        withEvents.login("alice", "passw0rd123", "pc-1", false, "test-ip-" + System.nanoTime());
        assertEquals(1, bus.published().size());
        assertTrue(bus.published().get(0) instanceof com.bb_docs.hermitix.server.api.event.ServerEvent.UserLoggedIn);
    }
}

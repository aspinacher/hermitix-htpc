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
import static org.junit.jupiter.api.Assertions.assertFalse;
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
        // Q2：非引导注册需 admin 授权（alice 为首用户=admin）
        Principal admin = auth.authenticate(auth.login("alice", "passw0rd123", "pc-1", false, "test-ip-" + System.nanoTime()).access());
        AuthServiceImpl.UserView second = AuthTestSupport.registerAuthorized(auth, admin, "bob", "passw0rd456",
                "test-ip-" + System.nanoTime());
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
        Principal admin = auth.authenticate(auth.login("alice", "passw0rd123", "pc", false, "test-ip-" + System.nanoTime()).access());
        assertEquals(ErrorCode.CONFLICT, assertThrows(ApiException.class,
                () -> AuthTestSupport.registerAuthorized(auth, admin, "alice", "passw0rd123", "test-ip-" + System.nanoTime())).code());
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
    @DisplayName("Q2 授权矩阵：引导后匿名注册 401；user 角色 403；admin 授权成功（默认 user）")
    void registerRequiresAdminAfterBootstrap() {
        // 引导：users 空表，匿名注册得 admin（Q2 的出生点）
        assertTrue(auth.isFirstUser());
        auth.register("dad", "passw0rd123", null, "test-ip-" + System.nanoTime());
        assertFalse(auth.isFirstUser());

        // 引导后匿名注册：未认证 401（且不得借此探测用户名——早于重名检查）
        ApiException anonymous = assertThrows(ApiException.class,
                () -> auth.register("kid", "passw0rd123", null, "test-ip-" + System.nanoTime()));
        assertEquals(ErrorCode.UNAUTHORIZED, anonymous.code());
        // 序位断言：已存在用户名同样 401（而非 409）——未授权调用不得枚举用户
        ApiException anonymousExisting = assertThrows(ApiException.class,
                () -> auth.register("dad", "passw0rd123", null, "test-ip-" + System.nanoTime()));
        assertEquals(ErrorCode.UNAUTHORIZED, anonymousExisting.code());

        // 普通用户（无 auth:user:manage）授权：403
        Principal admin = auth.authenticate(auth.login("dad", "passw0rd123", "pc-1", false, "test-ip-" + System.nanoTime()).access());
        AuthServiceImpl.UserView mom = AuthTestSupport.registerAuthorized(auth, admin, "mom", "passw0rd123",
                "test-ip-" + System.nanoTime());
        assertEquals(java.util.List.of("user"), mom.roles());
        Principal user = auth.authenticate(auth.login("mom", "passw0rd123", "pc-2", false, "test-ip-" + System.nanoTime()).access());
        ApiException forbidden = assertThrows(ApiException.class,
                () -> AuthTestSupport.registerAuthorized(auth, user, "kid", "passw0rd123", "test-ip-" + System.nanoTime()));
        assertEquals(ErrorCode.FORBIDDEN, forbidden.code());

        // admin（dad）授权成功，新成员默认 user
        AuthServiceImpl.UserView kid = AuthTestSupport.registerAuthorized(auth, admin, "kid", "passw0rd123",
                "test-ip-" + System.nanoTime());
        assertEquals(java.util.List.of("user"), kid.roles());
        assertEquals("kid", kid.username());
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

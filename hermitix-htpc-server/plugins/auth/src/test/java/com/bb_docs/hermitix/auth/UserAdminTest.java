package com.bb_docs.hermitix.auth;

import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import com.bb_docs.hermitix.server.api.security.Principal;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

/** FP-C15/C16 管理端点：角色/禁用/重置密码，权限 auth:user:manage；禁用全吊销。 */
class UserAdminTest {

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
    @DisplayName("admin 改角色/禁用/重置密码全链路；禁用用户登录 403 且旧 access 失效")
    void adminManagementFlow() {
        // Q2：root 为引导首用户=admin；victim 由 root 授权创建
        auth.register("root", "passw0rd123", null, "test-ip-" + System.nanoTime());
        Principal admin = auth.authenticate(auth.login("root", "passw0rd123", "pc", false, "test-ip-" + System.nanoTime()).access());
        AuthTestSupport.registerAuthorized(auth, admin, "victim", "victim-pass-1", "test-ip-" + System.nanoTime());

        assertTrue(admin.hasPermission("auth:user:manage"));

        auth.setRole("2", "admin");
        assertTrue(auth.authenticate(auth.login("victim", "victim-pass-1", "pc", false, "test-ip-" + System.nanoTime()).access()).hasRole("admin"));

        auth.setRole("2", "user");
        assertTrue(auth.authenticate(auth.login("victim", "victim-pass-1", "pc", false, "test-ip-" + System.nanoTime()).access()).hasRole("user"));

        auth.resetPassword("2", "reset-pass-9");
        ApiException oldLogin = assertThrows(ApiException.class, () -> auth.login("victim", "victim-pass-1", "pc", false, "test-ip-" + System.nanoTime()));
        assertEquals(ErrorCode.UNAUTHORIZED, oldLogin.code());
        auth.authenticate(auth.login("victim", "reset-pass-9", "pc", false, "test-ip-" + System.nanoTime()).access());

        // 禁用：旧 token 失效 + 登录 403
        AuthServiceImpl.AuthTokens beforeDisable = auth.login("victim", "reset-pass-9", "pc", false, "test-ip-" + System.nanoTime());
        auth.setDisabled("2", true);
        ApiException disabledLogin = assertThrows(ApiException.class, () -> auth.login("victim", "reset-pass-9", "pc", false, "test-ip-" + System.nanoTime()));
        assertEquals(ErrorCode.FORBIDDEN, disabledLogin.code());
        ApiException dead = assertThrows(ApiException.class, () -> auth.authenticate(beforeDisable.access()));
        assertEquals(ErrorCode.UNAUTHORIZED, dead.code());

        auth.setDisabled("2", false);
        auth.authenticate(auth.login("victim", "reset-pass-9", "pc", false, "test-ip-" + System.nanoTime()).access());
    }

    @Test
    @DisplayName("普通用户无 auth:user:manage：管理操作 403（越权拦截）")
    void nonAdminForbidden() {
        auth.register("root", "passw0rd123", null, "test-ip-" + System.nanoTime());
        Principal admin = auth.authenticate(auth.login("root", "passw0rd123", "pc", false, "test-ip-" + System.nanoTime()).access());
        AuthTestSupport.registerAuthorized(auth, admin, "bob", "passw0rd456", "test-ip-" + System.nanoTime());
        Principal bob = auth.authenticate(auth.login("bob", "passw0rd456", "pc", false, "test-ip-" + System.nanoTime()).access());
        assertTrue(bob.roles().contains("user"));
        ApiException failure = assertThrows(ApiException.class,
                () -> ScopedValue.where(AuthServiceImpl.CURRENT, bob)
                        .run(() -> auth.requirePermission("auth:user:manage")));
        assertEquals(ErrorCode.FORBIDDEN, failure.code());
    }
}

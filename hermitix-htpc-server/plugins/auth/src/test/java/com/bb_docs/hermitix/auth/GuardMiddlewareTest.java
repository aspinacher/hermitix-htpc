package com.bb_docs.hermitix.auth;

import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import com.bb_docs.hermitix.server.api.http.Middleware;
import com.bb_docs.hermitix.server.api.http.MiddlewareChain;
import com.bb_docs.hermitix.server.api.security.Principal;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import java.util.LinkedHashMap;
import java.util.Map;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

/** AuthService.guard() 中间件：无 token 401 / Bearer 有效放行并在 ScopedValue 绑定 Principal。
 *  另含 Q2 softGuard()：无头匿名放行（引导）/ 带头必须有效 Bearer / 禁「带头静默匿名」。 */
class GuardMiddlewareTest {

    private H2DataSupport.TestDataAccess data;
    private AuthServiceImpl auth;
    private Middleware guard;
    private Middleware softGuard;

    @BeforeEach
    void setUp() {
        data = H2DataSupport.migrated(H2DataSupport.uniqueTag());
        auth = AuthTestSupport.service(data);
        guard = auth.guard();
        softGuard = auth.softGuard();
        auth.register("alice", "passw0rd123", null, "guard-test-ip");
    }

    @AfterEach
    void tearDown() {
        AuthTestSupport.close(data);
    }

    @Test
    @DisplayName("无 Authorization 头：401")
    void missingTokenUnauthorized() {
        TestHttpExchange exchange = TestHttpExchange.json("GET", "/api/auth/me", null, Map.of());
        ApiException failure = assertThrows(ApiException.class,
                () -> guard.handle(exchange, chainThatFails()));
        assertEquals(ErrorCode.UNAUTHORIZED, failure.code());
    }

    @Test
    @DisplayName("Bearer 无效 token：401")
    void invalidTokenUnauthorized() {
        Map<String, String> headers = new LinkedHashMap<>();
        headers.put("Authorization", "Bearer not-a-jwt");
        TestHttpExchange exchange = new TestHttpExchange("GET", "/api/auth/me", headers, new byte[0]);
        ApiException failure = assertThrows(ApiException.class,
                () -> guard.handle(exchange, chainThatFails()));
        assertEquals(ErrorCode.UNAUTHORIZED, failure.code());
    }

    @Test
    @DisplayName("有效 Bearer：放行且 current() 取到绑定 Principal")
    void validTokenProceedsAndBindsPrincipal() throws Exception {
        AuthServiceImpl.AuthTokens tokens = auth.login("alice", "passw0rd123", "pc-1", false, "guard-test-ip");
        Map<String, String> headers = new LinkedHashMap<>();
        headers.put("Authorization", "Bearer " + tokens.access());
        TestHttpExchange exchange = new TestHttpExchange("GET", "/api/auth/me", headers, new byte[0]);

        boolean[] proceeded = {false};
        Principal[] bound = new Principal[1];
        guard.handle(exchange, exchange1 -> {
            proceeded[0] = true;
            bound[0] = auth.current();
        });

        assertTrue(proceeded[0], "有效 token 必须放行");
        Principal principal = bound[0];
        assertNotNull(principal);
        assertEquals("1", principal.userId());
        assertEquals("alice", principal.username());
    }

    private static MiddlewareChain chainThatFails() {
        return exchange -> {
            throw new AssertionError("无 token 不应放行");
        };
    }

    // ---------------------------------------------------------- Q2 softGuard

    @Test
    @DisplayName("softGuard 无 Authorization 头：匿名放行（冷启动引导，由 register 授权判定收口）")
    void softGuardMissingHeaderProceeds() throws Exception {
        TestHttpExchange exchange = TestHttpExchange.json("POST", "/api/auth/register", null, Map.of());
        boolean[] proceeded = {false};
        softGuard.handle(exchange, exchange1 -> proceeded[0] = true);
        assertTrue(proceeded[0], "无 Authorization 头必须匿名放行");
    }

    @Test
    @DisplayName("softGuard 带了头却无效 Bearer：401（禁「带头静默回落匿名」的歧义态）")
    void softGuardInvalidHeaderUnauthorized() {
        Map<String, String> headers = new LinkedHashMap<>();
        headers.put("Authorization", "Bearer not-a-jwt");
        TestHttpExchange exchange = new TestHttpExchange("POST", "/api/auth/register", headers, new byte[0]);
        ApiException failure = assertThrows(ApiException.class,
                () -> softGuard.handle(exchange, chainThatFails()));
        assertEquals(ErrorCode.UNAUTHORIZED, failure.code());
    }

    @Test
    @DisplayName("softGuard 非 Bearer 方案头：401；有效 Bearer：放行且绑定 Principal")
    void softGuardSchemeAndValidBearer() throws Exception {
        Map<String, String> scheme = new LinkedHashMap<>();
        scheme.put("Authorization", "Basic abc");
        TestHttpExchange schemeExchange = new TestHttpExchange("POST", "/api/auth/register", scheme, new byte[0]);
        ApiException failure = assertThrows(ApiException.class,
                () -> softGuard.handle(schemeExchange, chainThatFails()));
        assertEquals(ErrorCode.UNAUTHORIZED, failure.code());

        AuthServiceImpl.AuthTokens tokens = auth.login("alice", "passw0rd123", "pc-1", false, "guard-test-ip");
        Map<String, String> headers = new LinkedHashMap<>();
        headers.put("Authorization", "Bearer " + tokens.access());
        TestHttpExchange exchange = new TestHttpExchange("POST", "/api/auth/register", headers, new byte[0]);
        Principal[] bound = new Principal[1];
        softGuard.handle(exchange, exchange1 -> bound[0] = auth.current());
        assertNotNull(bound[0]);
        assertEquals("alice", bound[0].username());
    }
}

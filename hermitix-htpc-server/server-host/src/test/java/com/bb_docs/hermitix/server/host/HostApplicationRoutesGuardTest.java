package com.bb_docs.hermitix.server.host;

import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import com.bb_docs.hermitix.server.api.http.HttpRequest;
import com.bb_docs.hermitix.server.api.http.Middleware;
import com.bb_docs.hermitix.server.api.security.Principal;
import com.bb_docs.hermitix.server.api.spi.AuthService;
import com.bb_docs.hermitix.server.host.http.HttpExchangeImpl;
import com.bb_docs.hermitix.server.host.http.JsonMapper;
import com.bb_docs.hermitix.server.host.http.RouterImpl;
import com.fasterxml.jackson.databind.JsonNode;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import java.util.Map;
import java.util.Set;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * audit-286 S1-2 修复守护：/routes 运维端点挂 auth guard + admin 权限（auth:user:manage），
 * 与 lobby admin 26 端点同口径（LobbyEndpoints admin 中间件形态）。
 *
 * <p>断言：无 token → 401；有 token 无权限 → 403；admin → 200 且仍返回全量路由表
 * （运维/契约 diff 用途保留）。FakeAuthService 的 guard 形态对齐 auth-plugin
 * AuthServiceImpl（缺头 401 / Bearer 方案校验 / 绑定 Principal 后放行）。
 */
class HostApplicationRoutesGuardTest {

    private RouterImpl guardedRouter(AuthService auth) {
        RouterImpl router = new RouterImpl();
        HostApplication.registerRoutesEndpoint(router, auth);
        return router;
    }

    private HttpExchangeImpl exchange(String method, String path, Map<String, String> headers) {
        return new HttpExchangeImpl(new HttpRequest(method, path, null, headers, Map.of(), new byte[0]),
                Map.of(), "trace-routes-guard");
    }

    @Test
    @DisplayName("无 Authorization 头 → 401，路由表不得暴露")
    void routesWithoutTokenIsUnauthorized() {
        HttpExchangeImpl ex = exchange("GET", "/routes", Map.of());
        ApiException failure = assertThrows(ApiException.class,
                () -> guardedRouter(new FakeAuthService()).dispatch(ex));
        assertEquals(ErrorCode.UNAUTHORIZED, failure.code());
        assertEquals(401, failure.httpStatus());
    }

    @Test
    @DisplayName("有 token 无 auth:user:manage 权限 → 403")
    void routesWithoutPermissionIsForbidden() {
        HttpExchangeImpl ex = exchange("GET", "/routes", Map.of("Authorization", "Bearer user-token"));
        ApiException failure = assertThrows(ApiException.class,
                () -> guardedRouter(new FakeAuthService()).dispatch(ex));
        assertEquals(ErrorCode.FORBIDDEN, failure.code());
        assertEquals(403, failure.httpStatus());
    }

    @Test
    @DisplayName("admin token → 200 全量路由表（运维用途保留）")
    void routesWithAdminTokenReturnsRouteIndex() throws Exception {
        HttpExchangeImpl ex = exchange("GET", "/routes", Map.of("Authorization", "Bearer admin-token"));
        guardedRouter(new FakeAuthService()).dispatch(ex);
        assertEquals(200, ex.responseImpl().status());
        JsonNode root = JsonMapper.mapper().readTree(ex.responseImpl().bodyText());
        JsonNode data = root.get("data");
        assertNotNull(data, "信封应含 data（全量路由表）");
        assertTrue(data.has("GET /routes"), "data 应含全量路由表（含 GET /routes 本身）");
    }

    /** 测试替身：guard 形态对齐 auth-plugin AuthServiceImpl（单线程测试，bound 仅 guard 内写入）。 */
    private static final class FakeAuthService implements AuthService {

        private Principal bound;

        @Override
        public Middleware guard() {
            return (exchange, chain) -> {
                String header = exchange.request().header("Authorization");
                if (header == null || header.isBlank()) {
                    throw ApiException.unauthorized("缺少 Authorization 头");
                }
                String prefix = "Bearer ";
                if (!header.startsWith(prefix)) {
                    throw ApiException.unauthorized("Authorization 头须为 Bearer 方案");
                }
                String token = header.substring(prefix.length()).trim();
                bound = switch (token) {
                    case "admin-token" -> new Principal("u-admin", "u-admin", Set.of("admin"),
                            Set.of("auth:user:manage"), "dev-test");
                    case "user-token" -> new Principal("u-user", "u-user", Set.of(), Set.of(), "dev-test");
                    default -> throw ApiException.unauthorized("token 无效");
                };
                try {
                    chain.proceed(exchange);
                } catch (RuntimeException failure) {
                    throw failure;
                } catch (Exception failure) {
                    throw new IllegalStateException("中间件链推进失败", failure);
                }
            };
        }

        @Override
        public void requirePermission(String permission) {
            if (bound == null) {
                throw ApiException.unauthorized("当前请求未认证（无 Principal）");
            }
            if (!bound.hasPermission(permission)) {
                throw ApiException.forbidden("缺少权限: " + permission);
            }
        }

        @Override
        public Principal authenticate(String token) {
            throw new UnsupportedOperationException();
        }

        @Override
        public void setUserRole(String userId, String role) {
            throw new UnsupportedOperationException();
        }

        @Override
        public void setUserDisabled(String userId, boolean disabled) {
            throw new UnsupportedOperationException();
        }

        @Override
        public void resetUserPassword(String userId, String newPassword) {
            throw new UnsupportedOperationException();
        }

        @Override
        public Principal current() {
            return bound;
        }
    }
}

package com.bb_docs.hermitix.music;

import com.bb_docs.hermitix.music.service.MusicGuard;
import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import com.bb_docs.hermitix.server.api.security.Principal;
import com.bb_docs.hermitix.server.api.spi.AuthService;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import java.util.Map;
import java.util.Set;
import java.util.concurrent.atomic.AtomicBoolean;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * MUS-15 401 边界：MusicGuard（歌词四条路由共用的路由级 guard）无凭证行为单测。
 *
 * <p>说明：music 测试路由不执行中间件（Principal 由 exchange attr 预置，见 MusicOwnershipTest 口径），
 * 故歌词路由的 401 路径在此对 MusicGuard 本身做单测；路由与 guard 的装配关系由
 * MusicLyricsRouteOrderTest 的中间件计数断言覆盖。
 */
class MusicLyricsGuardTest {

    /** 可配置替身：guard/authenticate 行为由测试注入。 */
    private static final class StubAuth implements AuthService {
        private Principal principal;

        @Override
        public com.bb_docs.hermitix.server.api.http.Middleware guard() {
            return (exchange, chain) -> chain.proceed(exchange);
        }

        @Override
        public Principal authenticate(String token) {
            if (principal == null) {
                throw new IllegalStateException("stub principal 未设置");
            }
            return principal;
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
        public void requirePermission(String permission) {
            throw new UnsupportedOperationException();
        }

        @Override
        public Principal current() {
            throw new UnsupportedOperationException();
        }
    }

    @Test
    @DisplayName("无 Authorization 头且无 token 查询参数 → 401（链不执行）")
    void missingCredentialsRejected() {
        StubAuth auth = new StubAuth();
        com.bb_docs.hermitix.server.api.http.Middleware guard = MusicGuard.guard(auth);
        MusicTestExchange exchange = new MusicTestExchange("GET", "/api/music/tracks/t1/lyrics",
                Map.of(), null, (String) null);
        AtomicBoolean proceeded = new AtomicBoolean(false);
        ApiException failure = assertThrows(ApiException.class,
                () -> guard.handle(exchange, ex -> proceeded.set(true)));
        assertEquals(ErrorCode.UNAUTHORIZED, failure.code());
        assertFalse(proceeded.get(), "无凭证不得放行到 handler");
    }

    @Test
    @DisplayName("Bearer 头存在 → 委派 auth.guard()（stub 放行）")
    void bearerHeaderDelegates() throws Exception {
        StubAuth auth = new StubAuth();
        com.bb_docs.hermitix.server.api.http.Middleware guard = MusicGuard.guard(auth);
        MusicTestExchange exchange = new MusicTestExchange("GET", "/api/music/tracks/t1/lyrics",
                Map.of(), null, (byte[]) null, Map.of("Authorization", "Bearer t"));
        AtomicBoolean proceeded = new AtomicBoolean(false);
        guard.handle(exchange, ex -> proceeded.set(true));
        assertTrue(proceeded.get());
    }

    @Test
    @DisplayName("?token= 查询参数 → auth.authenticate 出 Principal，userIdOf 可取")
    void queryTokenAuthenticates() throws Exception {
        StubAuth auth = new StubAuth();
        auth.principal = new Principal("u9", "u9", Set.of(), Set.of(), "test-device");
        com.bb_docs.hermitix.server.api.http.Middleware guard = MusicGuard.guard(auth);
        MusicTestExchange exchange = new MusicTestExchange("GET", "/api/music/tracks/t1/lyrics",
                Map.of(), "token=abc", (String) null);
        AtomicBoolean proceeded = new AtomicBoolean(false);
        guard.handle(exchange, ex -> proceeded.set(true));
        assertTrue(proceeded.get());
        assertEquals("u9", MusicGuard.userIdOf(exchange, auth));
        assertEquals(auth.principal, exchange.attr(MusicGuard.PRINCIPAL_ATTR, Principal.class));
    }
}
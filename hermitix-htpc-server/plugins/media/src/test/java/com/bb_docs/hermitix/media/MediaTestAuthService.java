package com.bb_docs.hermitix.media;

import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.Middleware;
import com.bb_docs.hermitix.server.api.security.Principal;
import com.bb_docs.hermitix.server.api.spi.AuthService;

import java.util.Set;

/**
 * 测试 AuthService：guard 直通（路由级中间件在测试路由表中不执行）；
 * authenticate 仅认 "good-token"（供 AuthFlow.guard 的 ?token= 路径正反测试），其余抛 401。
 */
final class MediaTestAuthService implements AuthService {

    static final String GOOD_TOKEN = "good-token";

    @Override
    public Middleware guard() {
        return (exchange, chain) -> chain.proceed(exchange);
    }

    @Override
    public void setUserRole(String userId, String role) {
        throw new UnsupportedOperationException("media 端点测试不需要");
    }

    @Override
    public void setUserDisabled(String userId, boolean disabled) {
        throw new UnsupportedOperationException("media 端点测试不需要");
    }

    @Override
    public void resetUserPassword(String userId, String newPassword) {
        throw new UnsupportedOperationException("media 端点测试不需要");
    }

    @Override
    public Principal authenticate(String token) {
        if (GOOD_TOKEN.equals(token)) {
            return new Principal("u-token", "u-token", Set.of(), Set.of(), "dev-test");
        }
        throw ApiException.unauthorized("token 无效");
    }

    @Override
    public void requirePermission(String permission) {
        throw new UnsupportedOperationException("media 端点测试不需要");
    }

    @Override
    public Principal current() {
        return null;
    }
}
package com.bb_docs.hermitix.music;

import com.bb_docs.hermitix.server.api.http.Middleware;
import com.bb_docs.hermitix.server.api.security.Principal;
import com.bb_docs.hermitix.server.api.spi.AuthService;

/** 测试 AuthService：端点注册需要 guard；用户身份由 exchange attr 预置。 */
final class MusicTestAuthService implements AuthService {

    @Override
    public Middleware guard() {
        return (exchange, chain) -> chain.proceed(exchange);
    }

    @Override
    public void setUserRole(String userId, String role) {
        throw new UnsupportedOperationException("music 端点测试不需要");
    }

    @Override
    public void setUserDisabled(String userId, boolean disabled) {
        throw new UnsupportedOperationException("music 端点测试不需要");
    }

    @Override
    public void resetUserPassword(String userId, String newPassword) {
        throw new UnsupportedOperationException("music 端点测试不需要");
    }

    @Override
    public Principal authenticate(String token) {
        throw new UnsupportedOperationException("music 端点测试不需要");
    }

    @Override
    public void requirePermission(String permission) {
        throw new UnsupportedOperationException("music 端点测试不需要");
    }

    @Override
    public Principal current() {
        throw new UnsupportedOperationException("music 端点测试不需要");
    }
}

package com.bb_docs.hermitix.learn;

import com.bb_docs.hermitix.server.api.http.Middleware;
import com.bb_docs.hermitix.server.api.security.Principal;
import com.bb_docs.hermitix.server.api.spi.AuthService;

/** 测试用 AuthService：只保证 register() 期 guard() 可用；Principal 由 exchange attr 预置（G16 单测）。 */
final class LearnTestAuthService implements AuthService {

    @Override
    public Middleware guard() {
        return (exchange, chain) -> chain.proceed(exchange);
    }

    @Override
    public void setUserRole(String userId, String role) {
        throw new UnsupportedOperationException("learn G16 测试不需要");
    }

    @Override
    public void setUserDisabled(String userId, boolean disabled) {
        throw new UnsupportedOperationException("learn G16 测试不需要");
    }

    @Override
    public void resetUserPassword(String userId, String newPassword) {
        throw new UnsupportedOperationException("learn G16 测试不需要");
    }

    @Override
    public Principal authenticate(String token) {
        throw new UnsupportedOperationException("learn G16 测试不需要");
    }

    @Override
    public void requirePermission(String permission) {
        throw new UnsupportedOperationException("learn G16 测试不需要");
    }

    @Override
    public Principal current() {
        throw new UnsupportedOperationException("learn G16 测试不需要");
    }
}

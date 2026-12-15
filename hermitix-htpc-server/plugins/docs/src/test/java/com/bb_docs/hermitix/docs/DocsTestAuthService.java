package com.bb_docs.hermitix.docs;

import com.bb_docs.hermitix.server.api.http.Middleware;
import com.bb_docs.hermitix.server.api.security.Principal;
import com.bb_docs.hermitix.server.api.spi.AuthService;

import java.util.Set;

/** 测试 AuthService：端点注册需要 guard；用户身份由 exchange attr 预置（形态对齐 VisionTestAuthService）。 */
final class DocsTestAuthService implements AuthService {

    static Principal principalOf(String userId) {
        return new Principal(userId, userId, Set.of(), Set.of(), "docs-test-device");
    }

    @Override
    public Middleware guard() {
        return (exchange, chain) -> chain.proceed(exchange);
    }

    @Override
    public void setUserRole(String userId, String role) {
        throw new UnsupportedOperationException("docs 端点测试不需要");
    }

    @Override
    public void setUserDisabled(String userId, boolean disabled) {
        throw new UnsupportedOperationException("docs 端点测试不需要");
    }

    @Override
    public void resetUserPassword(String userId, String newPassword) {
        throw new UnsupportedOperationException("docs 端点测试不需要");
    }

    @Override
    public Principal authenticate(String token) {
        throw new UnsupportedOperationException("docs 端点测试不需要");
    }

    @Override
    public void requirePermission(String permission) {
        throw new UnsupportedOperationException("docs 端点测试不需要");
    }

    @Override
    public Principal current() {
        throw new UnsupportedOperationException("docs 端点测试不需要");
    }
}

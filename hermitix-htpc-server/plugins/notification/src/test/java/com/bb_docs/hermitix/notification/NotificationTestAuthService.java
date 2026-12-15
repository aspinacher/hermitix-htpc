package com.bb_docs.hermitix.notification;

import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.Middleware;
import com.bb_docs.hermitix.server.api.security.Principal;
import com.bb_docs.hermitix.server.api.spi.AuthService;

/**
 * 测试 AuthService：guard 以 exchange 预置的 Principal attr 为认证凭据（缺失=401，
 * 供未登录口径实测）；current() 恒 null——端点 userIdOf 在测试期只走 attr 路径。
 */
final class NotificationTestAuthService implements AuthService {

    @Override
    public Middleware guard() {
        return (exchange, chain) -> {
            Principal principal = exchange.attr(NotificationEndpoints.PRINCIPAL_ATTR, Principal.class);
            if (principal == null) {
                throw ApiException.unauthorized("缺少认证凭据");
            }
            chain.proceed(exchange);
        };
    }

    @Override
    public void setUserRole(String userId, String role) {
        throw new UnsupportedOperationException("notification 端点测试不需要");
    }

    @Override
    public void setUserDisabled(String userId, boolean disabled) {
        throw new UnsupportedOperationException("notification 端点测试不需要");
    }

    @Override
    public void resetUserPassword(String userId, String newPassword) {
        throw new UnsupportedOperationException("notification 端点测试不需要");
    }

    @Override
    public Principal authenticate(String token) {
        throw new UnsupportedOperationException("notification 端点测试不需要");
    }

    @Override
    public void requirePermission(String permission) {
        throw new UnsupportedOperationException("通知中心不加权限点（设计 §4）");
    }

    @Override
    public Principal current() {
        return null;
    }
}

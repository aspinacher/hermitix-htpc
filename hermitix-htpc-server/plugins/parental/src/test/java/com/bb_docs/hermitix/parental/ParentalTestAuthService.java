package com.bb_docs.hermitix.parental;

import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.Middleware;
import com.bb_docs.hermitix.server.api.security.Principal;
import com.bb_docs.hermitix.server.api.spi.AuthService;

/**
 * 测试 AuthService：guard 以 exchange 预置的 Principal attr 为认证凭据（缺失=401，供未登录口径实测）；
 * requirePermission 按绑定 Principal 的 permissions 判定（缺失=403，照 AuthServiceImpl 语义）；
 * current() 返回当前绑定（guard 中间件在测试路由单线程内同步设置，模拟 ScopedValue 绑定）。
 */
final class ParentalTestAuthService implements AuthService {

    private Principal bound;

    @Override
    public Middleware guard() {
        return (exchange, chain) -> {
            Principal principal = exchange.attr(ParentalEndpoints.PRINCIPAL_ATTR, Principal.class);
            if (principal == null) {
                throw ApiException.unauthorized("缺少认证凭据");
            }
            bound = principal;
            chain.proceed(exchange);
        };
    }

    @Override
    public void setUserRole(String userId, String role) {
        throw new UnsupportedOperationException("parental 端点测试不需要");
    }

    @Override
    public void setUserDisabled(String userId, boolean disabled) {
        throw new UnsupportedOperationException("parental 端点测试不需要");
    }

    @Override
    public void resetUserPassword(String userId, String newPassword) {
        throw new UnsupportedOperationException("parental 端点测试不需要");
    }

    @Override
    public Principal authenticate(String token) {
        throw new UnsupportedOperationException("parental 端点测试不需要");
    }

    @Override
    public void requirePermission(String permission) {
        if (bound == null) {
            throw ApiException.unauthorized("当前请求未认证");
        }
        if (!bound.hasPermission(permission)) {
            throw ApiException.forbidden("缺少权限: " + permission);
        }
    }

    @Override
    public Principal current() {
        return bound;
    }
}

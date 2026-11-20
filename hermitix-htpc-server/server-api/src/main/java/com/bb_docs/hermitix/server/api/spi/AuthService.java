package com.bb_docs.hermitix.server.api.spi;

import com.bb_docs.hermitix.server.api.http.Middleware;
import com.bb_docs.hermitix.server.api.security.Principal;

/** 认证 SPI（auth-plugin 实现）：token 校验 + 授权判定。 */
public interface AuthService {

    /** 鉴权中间件：读 Authorization Bearer → authenticate → ScopedValue 绑定 Principal → 放行（默认未实现）。 */
    default Middleware guard() {
        throw new UnsupportedOperationException("auth-plugin 未提供 guard()");
    }

    /** 校验 token；失败抛 ApiException(UNAUTHORIZED)。 */
    /** 用户管理（auth-plugin 实现；lobby 的 /api/admin/users/* 契约经此委托，能力单一归属 auth）。 */
    void setUserRole(String userId, String role);

    void setUserDisabled(String userId, boolean disabled);

    void resetUserPassword(String userId, String newPassword);

    Principal authenticate(String token);

    /** 权限点命名规范 <plugin>:<resource>:<action>。 */
    void requirePermission(String permission);

    Principal current();
}

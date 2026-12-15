package com.bb_docs.hermitix.lobby;

import com.bb_docs.hermitix.server.api.http.Middleware;
import com.bb_docs.hermitix.server.api.security.Principal;
import com.bb_docs.hermitix.server.api.spi.AuthService;

import java.util.Set;

/** 测试 AuthService：current() 返回可配置 Principal（端点直接读 current，非 exchange attr）。 */
final class LobbyTestAuthService implements AuthService {

    private volatile Principal current;

    void setCurrent(Principal principal) {
        this.current = principal;
    }

    static Principal principal(String userId, boolean admin) {
        return new Principal(userId, "u" + userId, admin ? Set.of("admin") : Set.of(),
                admin ? Set.of("auth:user:manage") : Set.of(), "test-device");
    }

    @Override public Middleware guard() { return (exchange, chain) -> chain.proceed(exchange); }
    @Override public void setUserRole(String userId, String role) { }
    @Override public void setUserDisabled(String userId, boolean disabled) { }
    @Override public void resetUserPassword(String userId, String newPassword) { }
    @Override public Principal authenticate(String token) { throw new UnsupportedOperationException("端点测试不用"); }
    @Override public void requirePermission(String permission) { }
    @Override public Principal current() { return current; }
}

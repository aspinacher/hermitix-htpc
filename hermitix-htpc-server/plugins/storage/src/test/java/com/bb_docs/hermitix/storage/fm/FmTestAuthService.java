package com.bb_docs.hermitix.storage.fm;

import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.Middleware;
import com.bb_docs.hermitix.server.api.security.Principal;
import com.bb_docs.hermitix.server.api.spi.AuthService;

import java.util.Set;

/**
 * Fake AuthService for FM permission tests: guard either passes through (Principal via current())
 * or rejects with 401 (bad-token path). current() returns the configured principal.
 */
final class FmTestAuthService implements AuthService {

    enum Guard {
        PASS,
        UNAUTHORIZED
    }

    private Guard guard = Guard.PASS;
    private Principal principal;

    void withGuard(Guard value) {
        this.guard = value;
    }

    void withPrincipal(Principal value) {
        this.principal = value;
    }

    static Principal admin(String username) {
        return new Principal("u-" + username, username, Set.of("admin"), Set.of(), "dev-test");
    }

    static Principal user(String username) {
        return new Principal("u-" + username, username, Set.of("user"), Set.of(), "dev-test");
    }

    @Override
    public Middleware guard() {
        return (exchange, chain) -> {
            if (guard == Guard.UNAUTHORIZED) {
                throw ApiException.unauthorized("token invalid");
            }
            chain.proceed(exchange);
        };
    }

    @Override
    public void setUserRole(String userId, String role) {
        throw new UnsupportedOperationException("fm tests do not need this");
    }

    @Override
    public void setUserDisabled(String userId, boolean disabled) {
        throw new UnsupportedOperationException("fm tests do not need this");
    }

    @Override
    public void resetUserPassword(String userId, String newPassword) {
        throw new UnsupportedOperationException("fm tests do not need this");
    }

    @Override
    public Principal authenticate(String token) {
        throw ApiException.unauthorized("token invalid");
    }

    @Override
    public void requirePermission(String permission) {
        throw new UnsupportedOperationException("fm tests do not need this");
    }

    @Override
    public Principal current() {
        return principal;
    }
}

package com.bb_docs.hermitix.taxonomy.service;

import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.HttpExchange;
import com.bb_docs.hermitix.server.api.http.Middleware;
import com.bb_docs.hermitix.server.api.security.Principal;
import com.bb_docs.hermitix.server.api.spi.AuthService;

/** taxonomy 侧认证流转（转调 auth-plugin，模式同 book/music）。 */
public final class TaxGuard {

    public static final String PRINCIPAL_ATTR = "taxonomy.principal";

    private TaxGuard() {
    }

    public static Middleware guard(AuthService auth) {
        return auth.guard();
    }

    public static String userIdOf(HttpExchange exchange, AuthService auth) {
        Principal principal = exchange.attr(PRINCIPAL_ATTR, Principal.class);
        if (principal == null) {
            principal = auth == null ? null : auth.current();
        }
        return principal == null ? "local" : principal.userId();
    }
}

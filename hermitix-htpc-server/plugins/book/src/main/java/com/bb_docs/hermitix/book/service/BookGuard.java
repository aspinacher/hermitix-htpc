package com.bb_docs.hermitix.book.service;

import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.HttpExchange;
import com.bb_docs.hermitix.server.api.http.Middleware;
import com.bb_docs.hermitix.server.api.security.Principal;
import com.bb_docs.hermitix.server.api.spi.AuthService;

/** book 侧认证流转（转调 auth-plugin，模式同 media/music/vision）。 */
public final class BookGuard {

    public static final String PRINCIPAL_ATTR = "book.principal";

    private static final String TOKEN_QUERY = "token";

    private BookGuard() {
    }

    public static Middleware guard(AuthService auth) {
        Middleware bearerGuard = auth.guard();
        return (exchange, chain) -> {
            String header = exchange.request().header("Authorization");
            if (header != null && !header.isBlank()) {
                bearerGuard.handle(exchange, chain);
                return;
            }
            String queryToken = exchange.request().queryParams().get(TOKEN_QUERY);
            if (queryToken != null && !queryToken.isBlank()) {
                Principal principal = auth.authenticate(queryToken.trim());
                exchange.attr(PRINCIPAL_ATTR, principal);
                chain.proceed(exchange);
                return;
            }
            throw ApiException.unauthorized("缺少 Authorization 头或 token 查询参数");
        };
    }

    public static String userIdOf(HttpExchange exchange, AuthService auth) {
        Principal principal = exchange.attr(PRINCIPAL_ATTR, Principal.class);
        if (principal == null) {
            principal = auth == null ? null : auth.current();
        }
        return principal == null ? "local" : principal.userId();
    }
}

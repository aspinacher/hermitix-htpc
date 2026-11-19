package com.bb_docs.hermitix.media.service;

import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.HttpExchange;
import com.bb_docs.hermitix.server.api.http.Middleware;
import com.bb_docs.hermitix.server.api.security.Principal;
import com.bb_docs.hermitix.server.api.spi.AuthService;

/**
 * media 侧认证流转（转调 auth-plugin，不自建认证）：
 * <ul>
 *   <li>pair / register / login / remember 由 auth-plugin 实现并注册 /api/auth/*，media 不注册该组路由；</li>
 *   <li>media 受保护路由挂本类组合的 guard：Authorization Bearer 走 auth.guard()（宿主统一 JWT 校验+Principal 绑定）；</li>
 *   <li>播放器直链兼容 {@code ?token=} 查询参数（04 §2.1 鉴权头 = Bearer 或 ?token=）：无 Authorization 头时取 query token，auth.authenticate 校验后经 exchange 属性下传 Principal。</li>
 * </ul>
 * 业务 user_id 一律取 {@link Principal#userId()}；auth.required=false 内网放行语义由调用方按配置决定是否挂 guard。
 */
public final class AuthFlow {

    /** exchange 属性键：?token= 兼容路径绑定的 Principal（Bearer 路径由 auth guard 的 ScopedValue 绑定）。 */
    public static final String PRINCIPAL_ATTR = "media.principal";

    private static final String TOKEN_QUERY = "token";

    private AuthFlow() {
    }

    /**
     * 受保护路由中间件：Bearer → auth.guard()；无头时回落 ?token=（media 契约的播放器直链场景）。
     * 两者都缺失 → 401。
     */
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

    /** 取当前请求 Principal：优先 exchange 属性（?token= 路径），回落 auth guard 的 ScopedValue 绑定；无则 401 */
    public static Principal principalOf(HttpExchange exchange, AuthService auth) {
        Principal principal = optionalPrincipal(exchange, auth);
        if (principal == null) {
            throw ApiException.unauthorized("当前请求未认证");
        }
        return principal;
    }

    /** 取当前请求 Principal（可为 null，用于 auth.required=false 的内网放行场景） */
    public static Principal optionalPrincipal(HttpExchange exchange, AuthService auth) {
        Principal fromAttr = exchange.attr(PRINCIPAL_ATTR, Principal.class);
        if (fromAttr != null) {
            return fromAttr;
        }
        return auth == null ? null : auth.current();
    }

    /**
     * 业务归属用户：鉴权开启取 Principal.userId()；未开启（无 Principal）回落请求体指定值或 'local'。
     *
     * @param bodyFallback 请求体中的 user_id 兼容值（旧客户端可显式传）；无 Principal 时才考虑
     */
    public static String userIdOf(HttpExchange exchange, AuthService auth, String bodyFallback) {
        Principal principal = optionalPrincipal(exchange, auth);
        if (principal != null) {
            return principal.userId();
        }
        return bodyFallback == null || bodyFallback.isBlank() ? "local" : bodyFallback;
    }
}

package com.bb_docs.hermitix.vision.service;

import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.HttpExchange;
import com.bb_docs.hermitix.server.api.http.Middleware;
import com.bb_docs.hermitix.server.api.security.Principal;
import com.bb_docs.hermitix.server.api.spi.AuthService;

/** vision 侧认证流转（转调 auth-plugin，模式同 media/music）。 */
public final class VisionGuard {

    public static final String PRINCIPAL_ATTR = "vision.principal";

    private static final String TOKEN_QUERY = "token";

    private VisionGuard() {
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

    /**
     * v2 图库解析：显式 galleryId → 校验成员身份（allowedRoles 非空时再校验角色）；
     * 缺省 → 用户默认图库（无则建「默认图库」，prefix=存储根）。
     */
    public static String resolveGalleryId(com.bb_docs.hermitix.server.api.spi.DataAccess data,
                                          String galleryId, String userId, String rootPrefix,
                                          String... allowedRoles) {
        com.bb_docs.hermitix.vision.mapper.GalleryMapper gm = data.mapper(com.bb_docs.hermitix.vision.mapper.GalleryMapper.class);
        if (galleryId != null && !galleryId.isBlank()) {
            String role = gm.roleOf(galleryId, userId);
            if (role == null) {
                throw ApiException.forbidden("无权访问该图库");
            }
            if (allowedRoles != null && allowedRoles.length > 0
                    && !java.util.Arrays.asList(allowedRoles).contains(role)) {
                throw ApiException.forbidden("权限不足（" + role + "）");
            }
            return galleryId;
        }
        com.bb_docs.hermitix.vision.model.Gallery found = gm.findDefault(userId);
        if (found != null) {
            return found.getId();
        }
        com.bb_docs.hermitix.vision.model.Gallery created = new com.bb_docs.hermitix.vision.model.Gallery();
        created.setId(java.util.UUID.randomUUID().toString());
        created.setOwnerId(userId);
        created.setName("默认图库");
        created.setPrefix(rootPrefix);
        created.setCreatedAt(java.time.LocalDateTime.now());
        gm.insert(created);
        gm.insertMember(created.getId(), userId, "owner");
        return created.getId();
    }
}

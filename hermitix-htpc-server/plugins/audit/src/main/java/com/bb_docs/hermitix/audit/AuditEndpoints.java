package com.bb_docs.hermitix.audit;

import com.bb_docs.hermitix.audit.mapper.AuditEventMapper;
import com.bb_docs.hermitix.server.api.http.HttpExchange;
import com.bb_docs.hermitix.server.api.http.Middleware;
import com.bb_docs.hermitix.server.api.http.Router;
import com.bb_docs.hermitix.server.api.spi.AuthService;
import com.bb_docs.hermitix.server.api.spi.DataAccess;

import java.util.LinkedHashMap;
import java.util.Map;

/** 审计查询端点（管理端：guard + audit:read 权限，与 lobby admin 路由同范式）。 */
final class AuditEndpoints {

    private final DataAccess data;
    private final AuthService auth;

    private AuditEndpoints(DataAccess data, AuthService auth) {
        this.data = data;
        this.auth = auth;
    }

    static void register(Router router, DataAccess data, AuthService auth) {
        AuditEndpoints endpoints = new AuditEndpoints(data, auth);
        Middleware guard = auth.guard();
        // 组合（lobby 同范式）：先 guard 绑定 Principal，再校验 audit:read 权限
        Middleware admin = (exchange, chain) -> guard.handle(exchange, authenticated -> {
            auth.requirePermission("audit:read");
            chain.proceed(authenticated);
        });
        router.get("/api/audit/events", admin, exchange -> endpoints.list(exchange));
    }

    private void list(HttpExchange exchange) {
        long page = parseLong(exchange.request().queryParams().get("page"), 1L);
        int size = (int) parseLong(exchange.request().queryParams().get("size"), 50L);
        int limit = Math.min(Math.max(size, 1), 200);
        long offset = Math.max(page - 1, 0) * limit;
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("page", page);
        out.put("size", limit);
        out.put("total", data.mapper(AuditEventMapper.class).count());
        out.put("events", data.mapper(AuditEventMapper.class).selectPage(offset, limit));
        exchange.response().json(200, out);
    }

    private static long parseLong(String raw, long def) {
        if (raw == null || raw.isBlank()) {
            return def;
        }
        try {
            return Long.parseLong(raw.trim());
        } catch (NumberFormatException failure) {
            return def;
        }
    }
}

package com.bb_docs.hermitix.console;

import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.HttpExchange;
import com.bb_docs.hermitix.server.api.http.Middleware;
import com.bb_docs.hermitix.server.api.http.Router;
import com.bb_docs.hermitix.server.api.plugin.PluginContext;
import com.bb_docs.hermitix.server.api.security.Principal;
import com.bb_docs.hermitix.server.api.spi.AuthService;
import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;

import java.util.LinkedHashMap;
import java.util.Map;

/**
 * 应用标题端点（可配置品牌）：
 * <ul>
 *   <li>GET /api/public/app-title —— 公开读（无鉴权中间件）：媒体播放器/控制台的登录页
 *       在未登录态也要显示标题；返回 {title}（宿主自动包 {code,message,data,traceId} 信封）。</li>
 *   <li>PUT /api/admin/app-title —— admin-only 写：body {title}；guard 范式与
 *       StorageEndpoints/ConfigEndpoints 同款（惰性取 AuthService → guard → admin 角色）。</li>
 * </ul>
 */
public final class AppTitleEndpoints {

    private static final ObjectMapper JSON = new ObjectMapper();

    private final PluginContext ctx;
    private final AppTitleService titles;

    private AppTitleEndpoints(PluginContext ctx, AppTitleService titles) {
        this.ctx = ctx;
        this.titles = titles;
    }

    public static void register(Router router, PluginContext ctx, AppTitleService titles) {
        AppTitleEndpoints ep = new AppTitleEndpoints(ctx, titles);
        Middleware admin = (exchange, chain) -> {
            AuthService auth = ctx.service(AuthService.class);
            if (auth == null) {
                throw ApiException.internal("auth-plugin not ready");
            }
            auth.guard().handle(exchange, authenticated -> {
                Principal p = auth.current();
                if (p == null || !p.hasRole("admin")) {
                    throw ApiException.forbidden("admin role required");
                }
                chain.proceed(authenticated);
            });
        };
        router.get("/api/public/app-title", ep::read);
        router.put("/api/admin/app-title", admin, ep::write);
    }

    private void read(HttpExchange e) {
        Map<String, Object> body = new LinkedHashMap<>();
        body.put("title", titles.title());
        e.response().json(200, body);
    }

    private void write(HttpExchange e) {
        JsonNode root;
        try {
            root = JSON.readTree(e.request().bodyText());
        } catch (Exception ex) {
            throw ApiException.badRequest("body is not valid JSON");
        }
        String title = root.path("title").asText(null);
        String saved = titles.save(title, actor(e));
        Map<String, Object> body = new LinkedHashMap<>();
        body.put("title", saved);
        e.response().json(200, body);
    }

    private String actor(HttpExchange e) {
        try {
            AuthService auth = ctx.service(AuthService.class);
            Principal p = auth == null ? null : auth.current();
            return p == null ? "admin" : p.username();
        } catch (Exception ex) {
            return "admin";
        }
    }
}

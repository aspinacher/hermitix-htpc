package com.bb_docs.hermitix.storage;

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
import java.util.List;
import java.util.Map;

/**
 * 存储配置管理 API（第232轮）：admin-only；密钥只写不回显；写操作发布 ConfigChanged 事件进审计。
 * 与 ConfigEndpoints（230 轮）同款 guard 范式（惰性取 AuthService）。
 */
public final class StorageEndpoints {

    private static final ObjectMapper JSON = new ObjectMapper();

    private final PluginContext ctx;
    private final StorageProfiles profiles;

    private StorageEndpoints(PluginContext ctx, StorageProfiles profiles) {
        this.ctx = ctx;
        this.profiles = profiles;
    }

    public static void register(Router router, PluginContext ctx, StorageProfiles profiles) {
        StorageEndpoints ep = new StorageEndpoints(ctx, profiles);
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
        router.get("/api/storage/profiles", admin, ep::list);
        router.post("/api/storage/profiles", admin, ep::create);
        router.put("/api/storage/profiles/{id}", admin, ep::update);
        router.delete("/api/storage/profiles/{id}", admin, ep::delete);
        router.post("/api/storage/profiles/{id}/test", admin, ep::test);
    }

    private void list(HttpExchange e) {
        List<Map<String, Object>> out = profiles.list().stream().map(StorageProfiles::safeView).toList();
        Map<String, Object> body = new LinkedHashMap<>();
        body.put("profiles", out);
        body.put("count", out.size());
        e.response().json(200, body);
    }

    private void create(HttpExchange e) {
        StorageProfile p = readBody(e);
        StorageProfile saved = profiles.save(actor(e), null, p);
        e.response().json(200, StorageProfiles.safeView(saved));
    }

    private void update(HttpExchange e) {
        String id = e.request().pathVar("id");
        StorageProfile p = readBody(e);
        StorageProfile saved = profiles.save(actor(e), id, p);
        e.response().json(200, StorageProfiles.safeView(saved));
    }

    private void delete(HttpExchange e) {
        profiles.delete(e.request().pathVar("id"));
        Map<String, Object> body = new LinkedHashMap<>();
        body.put("deleted", e.request().pathVar("id"));
        e.response().json(200, body);
    }

    private void test(HttpExchange e) {
        String id = e.request().pathVar("id");
        Map<String, Object> body = new LinkedHashMap<>();
        body.put("result", profiles.test(id));
        e.response().json(200, body);
    }

    private StorageProfile readBody(HttpExchange e) {
        JsonNode root;
        try {
            root = JSON.readTree(e.request().bodyText());
        } catch (Exception ex) {
            throw ApiException.badRequest("body is not valid JSON");
        }
        StorageProfile p = new StorageProfile();
        p.setName(root.path("name").asText(null));
        p.setScope(root.path("scope").asText("global"));
        p.setEndpoint(root.path("endpoint").asText(null));
        p.setPublicEndpoint(root.path("publicEndpoint").asText(null));
        p.setRegion(root.path("region").asText(null));
        p.setBucket(root.path("bucket").asText(null));
        // 第292轮：后端类型（缺省 S3）与 LOCAL 目录；按 type 的必填校验在 service 层（StorageProfiles.save）。
        p.setType(root.path("type").asText(null));
        p.setLocalPath(root.path("localPath").asText(null));
        p.setAccessKey(root.path("accessKey").asText(null));
        p.setSecretKey(root.path("secretKey").asText(null));
        p.setPathStyle(root.path("pathStyle").asBoolean(true));
        p.setEnabled(root.path("enabled").asBoolean(true));
        return p;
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

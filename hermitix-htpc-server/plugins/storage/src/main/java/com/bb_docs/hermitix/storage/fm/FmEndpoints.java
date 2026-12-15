package com.bb_docs.hermitix.storage.fm;

import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.HttpExchange;
import com.bb_docs.hermitix.server.api.http.Middleware;
import com.bb_docs.hermitix.server.api.http.Router;
import com.bb_docs.hermitix.server.api.plugin.PluginContext;
import com.bb_docs.hermitix.server.api.security.Principal;
import com.bb_docs.hermitix.server.api.spi.AuthService;
import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;

import java.time.Instant;
import java.time.LocalDate;
import java.time.ZoneOffset;
import java.time.format.DateTimeParseException;
import java.util.Locale;
import java.util.Map;
import java.util.Set;

/**
 * FM HTTP surface (file management domain P1 batch): /api/file/** admin-only console endpoints.
 *
 * <p>Contract notes (reported): S3 keys contain '/' so RoutePath {var} (single segment) cannot carry
 * them — object identity travels as query/body parameters instead of the doc draft's path variables
 * (/api/file/object/{key}/meta). All routes are static segments (no ordering hazards); the admin
 * guard mirrors StorageEndpoints (role admin; 401 from auth guard, 403 otherwise).
 */
public final class FmEndpoints {

    private static final ObjectMapper JSON = new ObjectMapper();
    private static final Set<String> SORTS = Set.of("name", "size", "time");
    private static final Set<String> ORDERS = Set.of("asc", "desc");

    private final PluginContext ctx;
    private final FmService fm;
    private final FmUsageService usage;

    private FmEndpoints(PluginContext ctx, FmService fm, FmUsageService usage) {
        this.ctx = ctx;
        this.fm = fm;
        this.usage = usage;
    }

    /** Admin guard (same shape as StorageEndpoints; extracted for direct permission tests). */
    public static Middleware adminGuard(PluginContext ctx) {
        return (exchange, chain) -> {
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
    }

    public static void register(Router router, PluginContext ctx, FmService fm, FmUsageService usage) {
        FmEndpoints ep = new FmEndpoints(ctx, fm, usage);
        Middleware admin = adminGuard(ctx);
        // FM-01 browse
        router.get("/api/file/buckets", admin, ep::buckets);
        router.get("/api/file/objects", admin, ep::objects);
        // FM-02 metadata
        router.get("/api/file/object/meta", admin, ep::meta);
        // FM-10/11/13 organize
        router.post("/api/file/rename", admin, ep::rename);
        router.post("/api/file/move", admin, ep::move);
        router.post("/api/file/prefix", admin, ep::createPrefix);
        // FM-14/15 recycle bin
        router.delete("/api/file/object", admin, ep::softDelete);
        router.get("/api/file/recycle", admin, ep::recycleList);
        router.post("/api/file/restore", admin, ep::restore);
        router.post("/api/file/purge", admin, ep::purge);
        router.post("/api/file/recycle/empty", admin, ep::emptyTrash);
        // FM-16 capacity
        router.get("/api/file/usage", admin, ep::usage);
    }

    // ---------------------------------------------------------------- handlers

    private void buckets(HttpExchange e) {
        e.response().json(200, Map.of("buckets", fm.buckets()));
    }

    private void objects(HttpExchange e) {
        Map<String, String> q = e.request().queryParams();
        String delimiter = opt(q, "delimiter");
        if (delimiter != null && !"/".equals(delimiter) && !"none".equalsIgnoreCase(delimiter)) {
            throw ApiException.badRequest("delimiter must be '/' or 'none': " + delimiter);
        }
        String sort = opt(q, "sort");
        if (sort != null && !SORTS.contains(sort)) {
            throw ApiException.badRequest("sort must be one of name|size|time: " + sort);
        }
        String order = opt(q, "order");
        if (order != null && !ORDERS.contains(order.toLowerCase(Locale.ROOT))) {
            throw ApiException.badRequest("order must be one of asc|desc: " + order);
        }
        FmService.ObjectsQuery query = new FmService.ObjectsQuery(
                opt(q, "profile"),
                opt(q, "bucket"),
                opt(q, "prefix"),
                delimiter == null || delimiter.isEmpty() ? "/" : delimiter,
                opt(q, "marker"),
                intParam(q, "maxKeys", 0),
                opt(q, "name"),
                opt(q, "type"),
                longParam(q, "minSize"),
                longParam(q, "maxSize"),
                instantParam(q, "after"),
                instantParam(q, "before"),
                sort,
                order);
        e.response().json(200, fm.listObjects(query));
    }

    private void meta(HttpExchange e) {
        Map<String, String> q = e.request().queryParams();
        String key = req(q, "key");
        e.response().json(200, fm.head(opt(q, "profile"), opt(q, "bucket"), key));
    }

    private void rename(HttpExchange e) {
        JsonNode body = body(e);
        e.response().json(200, fm.rename(actor(e),
                text(body, "profile"), text(body, "bucket"), req(body, "key"), req(body, "newKey")));
    }

    private void move(HttpExchange e) {
        JsonNode body = body(e);
        e.response().json(200, fm.move(actor(e),
                text(body, "profile"), text(body, "bucket"), req(body, "key"), req(body, "targetPrefix")));
    }

    private void createPrefix(HttpExchange e) {
        JsonNode body = body(e);
        e.response().json(200, fm.createPrefix(actor(e),
                text(body, "profile"), text(body, "bucket"), req(body, "prefix")));
    }

    private void softDelete(HttpExchange e) {
        Map<String, String> q = e.request().queryParams();
        // FM-19 SC-FM-07: confirmed=true is the explicit cascade gate for referenced objects
        // (same confirmed-flag convention as purge/empty; DELETE carries it as a query param).
        boolean confirmed = "true".equalsIgnoreCase(q.get("confirmed"));
        // COM-05 B3：eventOwner=Principal.userId()（通知路由目标；无 Principal → null 不发事件）
        e.response().json(200, fm.softDelete(actor(e), opt(q, "profile"), opt(q, "bucket"), req(q, "key"), confirmed, actorId(e)));
    }

    private void recycleList(HttpExchange e) {
        Map<String, String> q = e.request().queryParams();
        e.response().json(200, fm.trashList(opt(q, "profile"), opt(q, "bucket"), opt(q, "keyPrefix"),
                intParam(q, "limit", 0), intParam(q, "offset", 0)));
    }

    private void restore(HttpExchange e) {
        JsonNode body = body(e);
        e.response().json(200, fm.restore(actor(e),
                text(body, "profile"), text(body, "bucket"), req(body, "recycleId")));
    }

    private void purge(HttpExchange e) {
        JsonNode body = body(e);
        // COM-05 B3：eventOwner=Principal.userId()（同 softDelete 口径）
        e.response().json(200, fm.purge(actor(e),
                text(body, "profile"), text(body, "bucket"), req(body, "recycleId"), confirmed(body), actorId(e)));
    }

    private void emptyTrash(HttpExchange e) {
        JsonNode body = body(e);
        // COM-05 B3：eventOwner=Principal.userId()（同 softDelete 口径）
        e.response().json(200, fm.emptyTrash(actor(e),
                text(body, "profile"), text(body, "bucket"), confirmed(body), actorId(e)));
    }

    private void usage(HttpExchange e) {
        Map<String, String> q = e.request().queryParams();
        boolean refresh = "true".equalsIgnoreCase(opt(q, "refresh"));
        e.response().json(200, usage.usage(opt(q, "profile"), opt(q, "bucket"), opt(q, "prefix"), refresh));
    }

    // ---------------------------------------------------------------- request helpers

    private static String req(Map<String, String> q, String name) {
        String v = q.get(name);
        if (v == null || v.isBlank()) {
            throw ApiException.badRequest("missing required query parameter: " + name);
        }
        return v;
    }

    private static String opt(Map<String, String> q, String name) {
        String v = q.get(name);
        return v == null || v.isEmpty() ? null : v;
    }

    private static int intParam(Map<String, String> q, String name, int defaultValue) {
        String v = q.get(name);
        if (v == null || v.isEmpty()) {
            return defaultValue;
        }
        try {
            return Integer.parseInt(v);
        } catch (NumberFormatException failure) {
            throw ApiException.badRequest("parameter " + name + " must be an integer: " + v);
        }
    }

    private static Long longParam(Map<String, String> q, String name) {
        String v = q.get(name);
        if (v == null || v.isEmpty()) {
            return null;
        }
        try {
            return Long.parseLong(v);
        } catch (NumberFormatException failure) {
            throw ApiException.badRequest("parameter " + name + " must be an integer: " + v);
        }
    }

    /** Accepts ISO instant (2026-12-01T00:00:00Z) or date-only (2026-12-01 -> UTC start of day). */
    private static Instant instantParam(Map<String, String> q, String name) {
        String v = q.get(name);
        if (v == null || v.isEmpty()) {
            return null;
        }
        try {
            return Instant.parse(v);
        } catch (DateTimeParseException ignored) {
            // fall through to date-only
        }
        try {
            return LocalDate.parse(v).atStartOfDay().toInstant(ZoneOffset.UTC);
        } catch (DateTimeParseException failure) {
            throw ApiException.badRequest("parameter " + name + " must be ISO-8601 instant or date: " + v);
        }
    }

    private static JsonNode body(HttpExchange e) {
        try {
            JsonNode root = JSON.readTree(e.request().bodyText());
            if (root == null || !root.isObject()) {
                throw ApiException.badRequest("body must be a JSON object");
            }
            return root;
        } catch (ApiException direct) {
            throw direct;
        } catch (Exception failure) {
            throw ApiException.badRequest("body is not valid JSON");
        }
    }

    private static String text(JsonNode body, String field) {
        JsonNode node = body.get(field);
        if (node == null || node.isNull()) {
            return null;
        }
        return node.asText();
    }

    private static String req(JsonNode body, String field) {
        String v = text(body, field);
        if (v == null || v.isBlank()) {
            throw ApiException.badRequest("missing required body field: " + field);
        }
        return v;
    }

    private static boolean confirmed(JsonNode body) {
        JsonNode node = body.get("confirmed");
        return node != null && node.isBoolean() && node.asBoolean();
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

    /**
     * COM-05 B3：事件路由目标（Principal.userId()，通知中心 user_id 口径=Principal.userId()）。
     * 无 Principal/异常 → null（FmService 侧跳过事件——宁缺勿错投）。与 actor() 的 username
     * 口径并存：actor 供 FM 审计/展示（deletedBy），actorId 供事件通知路由。
     */
    private String actorId(HttpExchange e) {
        try {
            AuthService auth = ctx.service(AuthService.class);
            Principal p = auth == null ? null : auth.current();
            return p == null ? null : p.userId();
        } catch (Exception ex) {
            return null;
        }
    }
}

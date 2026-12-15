package com.bb_docs.hermitix.storage.fm;

import com.bb_docs.hermitix.server.api.http.HttpExchange;
import com.bb_docs.hermitix.server.api.http.Middleware;
import com.bb_docs.hermitix.server.api.http.Router;
import com.bb_docs.hermitix.server.api.plugin.PluginContext;
import com.fasterxml.jackson.databind.JsonNode;

import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/**
 * FM-19 reference-registry HTTP surface (storage-domain batch): /api/file/ref(s), admin-only
 * (same adminGuard as the fm-console batch routes; 401 from the auth guard, 403 otherwise).
 *
 * <p>Contract (reported): static segments only — object identity travels as body/query params
 * (S3 keys contain '/', RoutePath {var} cannot carry them; fm-console batch convention).
 * POST /api/file/ref registers a locator ref (idempotent); GET /api/file/refs reverse-lookups by
 * key (mode=object) or forward-lookups by domain entity (mode=entity); DELETE /api/file/ref
 * releases one locator ref. Delete protection itself is a FmService integration handoff
 * (FmService is read-only for this batch); FmRefService.countByKey is the hook.
 */
public final class FmRefEndpoints {

    private final PluginContext ctx;
    private final FmRefService refs;

    private FmRefEndpoints(PluginContext ctx, FmRefService refs) {
        this.ctx = ctx;
        this.refs = refs;
    }

    public static void register(Router router, PluginContext ctx, FmRefService refs) {
        FmRefEndpoints ep = new FmRefEndpoints(ctx, refs);
        Middleware admin = FmEndpoints.adminGuard(ctx);
        router.post("/api/file/ref", admin, ep::registerRef);
        router.get("/api/file/refs", admin, ep::listRefs);
        router.delete("/api/file/ref", admin, ep::releaseRef);
    }

    // ---------------------------------------------------------------- handlers

    private void registerRef(HttpExchange e) {
        JsonNode body = FmHttpSupport.body(e);
        Map<String, Object> out = refs.register(FmHttpSupport.actor(ctx, e),
                FmHttpSupport.text(body, "profile"),
                FmHttpSupport.text(body, "bucket"),
                FmHttpSupport.req(body, "key"),
                FmHttpSupport.text(body, "refDomain"),
                FmHttpSupport.text(body, "refEntityId"),
                FmHttpSupport.text(body, "refRole"));
        e.response().json(200, out);
    }

    private void listRefs(HttpExchange e) {
        Map<String, String> q = e.request().queryParams();
        String key = FmHttpSupport.optQuery(q, "key");
        String domain = FmHttpSupport.optQuery(q, "refDomain");
        String entity = FmHttpSupport.optQuery(q, "refEntityId");
        List<Map<String, Object>> items;
        String mode;
        if (key != null) {
            items = refs.listByKey(FmHttpSupport.optQuery(q, "profile"),
                    FmHttpSupport.optQuery(q, "bucket"), key);
            mode = "object";
        } else if (domain != null && entity != null) {
            items = refs.listByEntity(domain, entity);
            mode = "entity";
        } else {
            throw com.bb_docs.hermitix.server.api.http.ApiException.badRequest(
                    "either key=... or refDomain=...&refEntityId=... is required");
        }
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("mode", mode);
        out.put("items", items);
        out.put("count", items.size());
        e.response().json(200, out);
    }

    private void releaseRef(HttpExchange e) {
        Map<String, String> q = e.request().queryParams();
        boolean released = refs.release(FmHttpSupport.actor(ctx, e),
                FmHttpSupport.optQuery(q, "profile"),
                FmHttpSupport.optQuery(q, "bucket"),
                FmHttpSupport.reqQuery(q, "key"),
                FmHttpSupport.optQuery(q, "refDomain"),
                FmHttpSupport.optQuery(q, "refEntityId"));
        e.response().json(200, Map.of("released", released));
    }
}

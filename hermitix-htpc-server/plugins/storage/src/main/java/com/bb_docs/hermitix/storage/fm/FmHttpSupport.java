package com.bb_docs.hermitix.storage.fm;

import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.HttpExchange;
import com.bb_docs.hermitix.server.api.plugin.PluginContext;
import com.bb_docs.hermitix.server.api.security.Principal;
import com.bb_docs.hermitix.server.api.spi.AuthService;
import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;

import java.util.Map;

/**
 * Small request-parsing helpers shared by the storage-domain batch endpoint classes
 * (FM-07 transfer credentials, FM-19 refs). Same shape as the fm-console batch helpers in
 * FmEndpoints (kept private there); extracted here so new surfaces stay additive. ASCII-only.
 */
final class FmHttpSupport {

    private static final ObjectMapper JSON = new ObjectMapper();

    private FmHttpSupport() {
    }

    /** Parse a JSON object body; 400 on missing/invalid/non-object. */
    static JsonNode body(HttpExchange e) {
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

    static String text(JsonNode body, String field) {
        JsonNode node = body.get(field);
        return node == null || node.isNull() ? null : node.asText();
    }

    static String req(JsonNode body, String field) {
        String v = text(body, field);
        if (v == null || v.isBlank()) {
            throw ApiException.badRequest("missing required body field: " + field);
        }
        return v;
    }

    static Long longOrNull(JsonNode body, String field) {
        JsonNode node = body.get(field);
        if (node == null || node.isNull()) {
            return null;
        }
        if (!node.isNumber()) {
            throw ApiException.badRequest("body field " + field + " must be a number");
        }
        return node.asLong();
    }

    static String reqQuery(Map<String, String> q, String name) {
        String v = q.get(name);
        if (v == null || v.isBlank()) {
            throw ApiException.badRequest("missing required query parameter: " + name);
        }
        return v;
    }

    static String optQuery(Map<String, String> q, String name) {
        String v = q.get(name);
        return v == null || v.isEmpty() ? null : v;
    }

    /** Acting principal username (audit field); "admin" fallback mirrors FmEndpoints.actor. */
    static String actor(PluginContext ctx, HttpExchange e) {
        try {
            AuthService auth = ctx.service(AuthService.class);
            Principal p = auth == null ? null : auth.current();
            return p == null ? "admin" : p.username();
        } catch (Exception ex) {
            return "admin";
        }
    }
}

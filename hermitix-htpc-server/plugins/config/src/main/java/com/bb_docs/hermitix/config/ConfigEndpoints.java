package com.bb_docs.hermitix.config;

import com.bb_docs.hermitix.server.api.event.ServerEvent;
import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.HttpExchange;
import com.bb_docs.hermitix.server.api.http.Middleware;
import com.bb_docs.hermitix.server.api.http.Names;
import com.bb_docs.hermitix.server.api.http.Router;
import com.bb_docs.hermitix.server.api.plugin.PluginContext;
import com.bb_docs.hermitix.server.api.security.Principal;
import com.bb_docs.hermitix.server.api.spi.AuthService;
import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;

import java.time.Instant;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.TreeMap;
import java.util.regex.Pattern;

/**
 * Admin config API (round 230). Hard rules, not open questions:
 * 1) admin role only; 2) secret-like keys are write-only (GET redacts to ***);
 * 3) every write publishes ConfigChanged (audit records key only, never values);
 * 4) keys limited to server.* / plugins.* and pass Names validation;
 * 5) runtime in-memory only (container yml is read-only); persisted=false is reported honestly.
 * AuthService is resolved lazily per request because config-plugin loads before auth-plugin.
 */
public final class ConfigEndpoints {

    private static final Pattern SECRET_KEY = Pattern.compile(
            "(?i)(secret|password|passwd|token|credential|api[-_.]?key|private[-_.]?key|access[-_.]?key|secret[-_.]?key)");

    private static final String REDACTED = "***";
    private static final ObjectMapper JSON = new ObjectMapper();

    private final PluginContext ctx;
    private final YamlConfigService config;

    private ConfigEndpoints(PluginContext ctx, YamlConfigService config) {
        this.ctx = ctx;
        this.config = config;
    }

    public static void register(Router router, PluginContext ctx, YamlConfigService config) {
        ConfigEndpoints ep = new ConfigEndpoints(ctx, config);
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
        router.get("/api/admin/config", admin, ep::list);
        router.put("/api/admin/config", admin, ep::update);
    }

    private void list(HttpExchange e) {
        Map<String, String> snap = new TreeMap<>(config.snapshot());
        Map<String, String> out = new LinkedHashMap<>();
        List<String> writeOnly = new ArrayList<>();
        for (Map.Entry<String, String> en : snap.entrySet()) {
            if (isSecretKey(en.getKey())) {
                out.put(en.getKey(), REDACTED);
                writeOnly.add(en.getKey());
            } else {
                out.put(en.getKey(), en.getValue());
            }
        }
        Map<String, Object> body = new LinkedHashMap<>();
        body.put("keys", out);
        body.put("writeOnly", writeOnly);
        body.put("persisted", false);
        body.put("note", "runtime in-memory only; container yml is read-only mounted so restart loses changes. Secret-like keys are write-only and never echoed.");
        e.response().json(200, body);
    }

    private void update(HttpExchange e) {
        JsonNode root;
        try {
            root = JSON.readTree(e.request().bodyText());
        } catch (Exception ex) {
            throw ApiException.badRequest("body is not valid JSON");
        }
        JsonNode values = root.path("values");
        if (!values.isObject() || values.isEmpty()) {
            throw ApiException.validation("values must be a non-empty object {key: value}");
        }
        Map<String, String> applied = new LinkedHashMap<>();
        int count = 0;
        var it = values.fields();
        while (it.hasNext()) {
            Map.Entry<String, JsonNode> en = it.next();
            String key = en.getKey();
            String value = en.getValue().isNull() ? null : en.getValue().asText();
            validateKey(key);
            String old = config.set(key, value);
            applied.put(key, old == null ? "created" : "updated");
            count++;
            String pluginId = key.startsWith("plugins.")
                    ? key.substring("plugins.".length(), key.indexOf('.', "plugins.".length()))
                    : "server";
            try {
                ctx.events().publish(new ServerEvent.ConfigChanged(
                        pluginId, key, old == null ? "" : REDACTED, value == null ? "" : REDACTED, Instant.now()));
            } catch (Exception publishFailure) {
                System.getLogger("config-plugin").log(System.Logger.Level.WARNING,
                        "ConfigChanged publish failed key=" + key + " : " + publishFailure.getMessage());
            }
        }
        Map<String, Object> body = new LinkedHashMap<>();
        body.put("applied", applied);
        body.put("count", count);
        body.put("persisted", false);
        body.put("note", "written to runtime config; restart loses it (use env/yml in production). Secret-like keys stored but never echoed.");
        e.response().json(200, body);
    }

    private static void validateKey(String key) {
        if (key == null || key.isBlank()) {
            throw ApiException.validation("key must not be blank");
        }
        if (!key.startsWith("server.") && !key.startsWith("plugins.")) {
            throw ApiException.validation("key must start with server. or plugins.: " + key);
        }
        Names.requireSafe(key, "config key");
    }

    static boolean isSecretKey(String key) {
        return SECRET_KEY.matcher(key).find();
    }
}

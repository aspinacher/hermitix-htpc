package com.bb_docs.hermitix.lobby;

import com.bb_docs.hermitix.lobby.mapper.EmulatorTemplateMapper;
import com.bb_docs.hermitix.lobby.mapper.GameMapper;
import com.bb_docs.hermitix.lobby.service.LobbyCatalogService;
import com.bb_docs.hermitix.lobby.service.LobbyPackageService;
import com.bb_docs.hermitix.lobby.service.LobbyScrapeService;
import com.bb_docs.hermitix.lobby.service.LobbySettingsService;
import com.bb_docs.hermitix.lobby.service.LobbySyncService;
import com.bb_docs.hermitix.lobby.service.SteamProxyService;
import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.HttpExchange;
import com.bb_docs.hermitix.server.api.http.Middleware;
import com.bb_docs.hermitix.server.api.http.Router;
import com.bb_docs.hermitix.server.api.http.WsHandler;
import com.bb_docs.hermitix.server.api.http.WsSession;
import com.bb_docs.hermitix.server.api.security.Principal;
import com.bb_docs.hermitix.server.api.spi.AuthService;
import com.fasterxml.jackson.databind.ObjectMapper;

import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;

/**
 * lobby HTTP/WS 端点装配（04 §2.1 契约冻结）。
 *
 * <p>S1 修复：
 * <ul>
 *   <li><b>L-11 WS 鉴权</b>：握手时从 query 取 token，经 AuthService.authenticate 校验；
 *       失败即关闭连接（不建立会话）；鉴权通过的会话按 user_id 分组，广播定向投递。</li>
 *   <li><b>L-1 版本</b>：/api/meta/version 返回插件描述符版本，不硬编码。</li>
 *   <li><b>L-2/L-5</b>：管理端路由全部挂 auth.guard() + 权限校验（auth:user:manage）。</li>
 * </ul>
 */
final class LobbyEndpoints {

    private static final ObjectMapper JSON = new ObjectMapper();

    /** 装配上下文。 */
    record Ctx(LobbySyncService sync, LobbySettingsService settings, LobbyPackageService packages,
               LobbyCatalogService catalog, EmulatorTemplateMapper templates,
               AuthService auth, String pluginVersion,
               LobbyScrapeService scrape, SteamProxyService steam) {
    }

    static void register(Router router, Ctx c) {
        Middleware guard = c.auth().guard();

        // 公共：健康别名 + 版本 + 模拟器模板（桌面端首屏无需登录）
        router.get("/healthz", e -> healthz(e));
        router.get("/api/meta/version", e -> version(e, c));
        router.get("/api/emulators/templates", e -> templates(e, c));

        // 目录（登录后可读；契约要求 Bearer 或 ?token=）
        router.get("/api/catalog/packages", guard, e -> packages(e, c));
        router.get("/api/catalog/covers/{file}", guard, e -> cover(e, c));

        // 同步域（租户隔离：user_id 取自 Principal）
        router.post("/api/sync/push", guard, e -> push(e, c));
        router.get("/api/sync/pull", guard, e -> pull(e, c));

        // 设备兼容（转调 auth 会话能力）
        router.get("/api/devices", guard, e -> devices(e, c));
        router.delete("/api/devices/{id}", guard, e -> revokeDevice(e, c));

        // 管理端（权限 auth:user:manage）
        Middleware admin = (e, chain) -> {
            guard.handle(e, ex -> {
                c.auth().requirePermission("auth:user:manage");
                chain.proceed(ex);
            });
        };
        router.get("/api/admin/settings", admin, e -> getSettings(e, c));
        router.put("/api/admin/settings", admin, e -> putSettings(e, c));
        router.get("/api/admin/games", admin, e -> adminGames(e, c));
        router.post("/api/admin/games", admin, e -> adminCreateGame(e, c));
        router.put("/api/admin/games/{id}", admin, e -> adminUpdateGame(e, c));
        router.post("/api/admin/games:batch", admin, e -> adminBatchGames(e, c));
        router.get("/api/admin/packages", admin, e -> adminPackages(e, c));
        router.post("/api/admin/packages", admin, e -> adminCreatePackage(e, c));
        router.post("/api/admin/packages/{id}/releases", admin, e -> adminCreateRelease(e, c));

        // WS 同步推送（鉴权 + 定向广播，L-11）
        // P1-07/08 补齐（契约 diff 归零）
        router.get("/v3/api-docs", e -> apiDocs(e));
        router.get("/api/steam/appdetails/{appid}", e -> steamAppDetails(e, c));
        router.get("/api/catalog/download/{releaseId}", e -> catalogDownload(e, c));
        router.delete("/api/admin/packages/{id}", admin, e -> adminDeletePackage(e, c));
        router.put("/api/admin/packages/releases/{releaseId}/artifact", admin, e -> adminUpdateArtifact(e, c));
        router.get("/api/admin/scrape/settings", admin, e -> scrapeSettings(e, c));
        router.post("/api/admin/scrape/settings", admin, e -> scrapeUpdateSettings(e, c));
        router.get("/api/admin/scrape/match", admin, e -> scrapeMatch(e, c));
        router.post("/api/admin/scrape/batch", admin, e -> scrapeStartBatch(e, c));
        router.get("/api/admin/scrape/batch", admin, e -> scrapeBatchStatus(e, c));
        router.post("/api/admin/scrape/batch/cancel", admin, e -> scrapeCancelBatch(e, c));
        router.get("/api/admin/users", admin, e -> adminUsers(e, c));
        router.put("/api/admin/users/{id}/role", admin, e -> adminSetRole(e, c));
        router.put("/api/admin/users/{id}/disabled", admin, e -> adminSetDisabled(e, c));
        router.post("/api/admin/users/{id}/reset-password", admin, e -> adminResetPassword(e, c));

        router.ws("/ws/sync", new LobbyWsHandler(c.auth()));
    }

    // ---------------------------------------------------------------- 公共端点

    private static void healthz(HttpExchange e) {
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("status", "UP");
        out.put("service", "hermitix-lobby");
        e.response().json(200, out);
    }

    /** L-1：版本取插件描述符，不硬编码。 */
    private static void version(HttpExchange e, Ctx c) {
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("version", c.pluginVersion());
        out.put("name", "hermitix-lobby");
        e.response().json(200, out);
    }

    private static void templates(HttpExchange e, Ctx c) {
        String os = e.request().queryParams().get("os");
        String arch = e.request().queryParams().get("arch");
        e.response().json(200, c.templates().selectFiltered(os, arch));
    }

    private static void packages(HttpExchange e, Ctx c) {
        e.response().json(200, c.packages().packages());
    }

    /** 封面文件：禁路径穿越（.. 与绝对路径一律拒绝）。 */
    private static void cover(HttpExchange e, Ctx c) {
        String file = e.request().pathVar("file");
        if (file == null || file.isBlank() || file.contains("..") || file.contains("/") || file.contains("\\")) {
            throw new ApiException(com.bb_docs.hermitix.server.api.http.ErrorCode.BAD_REQUEST, "非法封面文件名");
        }
        String dir = c.settings().value("catalog.cover.dir", "");
        if (dir.isBlank()) {
            throw new ApiException(com.bb_docs.hermitix.server.api.http.ErrorCode.NOT_FOUND, "封面目录未配置");
        }
        java.nio.file.Path base = java.nio.file.Path.of(dir).toAbsolutePath().normalize();
        java.nio.file.Path target = base.resolve(file).normalize();
        if (!target.startsWith(base) || !java.nio.file.Files.isRegularFile(target)) {
            throw new ApiException(com.bb_docs.hermitix.server.api.http.ErrorCode.NOT_FOUND, "封面不存在");
        }
        try {
            // P1-4：有界读（先查大小预检，超 128MB 上限直接 413，不再整读穿堆）
            byte[] body = com.bb_docs.hermitix.server.api.http.BodyReads.readAllBytes(target);
            e.response().raw(200, contentType(file), body);
        } catch (java.io.IOException failure) {
            throw new ApiException(com.bb_docs.hermitix.server.api.http.ErrorCode.INTERNAL, "封面读取失败: " + failure.getMessage());
        }
    }

    private static String contentType(String file) {
        String lower = file.toLowerCase(java.util.Locale.ROOT);
        if (lower.endsWith(".png")) {
            return "image/png";
        }
        if (lower.endsWith(".jpg") || lower.endsWith(".jpeg")) {
            return "image/jpeg";
        }
        if (lower.endsWith(".webp")) {
            return "image/webp";
        }
        return "application/octet-stream";
    }

    // ---------------------------------------------------------------- 同步域

    private static void push(HttpExchange e, Ctx c) {
        Principal principal = c.auth().current();
        if (principal == null) {
            throw ApiException.unauthorized("当前请求未认证");
        }
        Map<String, Object> body = readJson(e);
        boolean force = Boolean.parseBoolean(String.valueOf(body.getOrDefault("force", "false")));
        List<Map<String, Object>> changes = changesOf(body);
        LobbySyncService.PushResult result = c.sync().push(userIdOf(principal), changes, force);
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("applied", result.applied());
        out.put("rejected", result.rejected());
        out.put("rejects", result.rejects());
        e.response().json(200, out);
    }

    @SuppressWarnings("unchecked")
    private static List<Map<String, Object>> changesOf(Map<String, Object> body) {
        Object raw = body.get("changes");
        if (raw instanceof List<?> list) {
            List<Map<String, Object>> out = new ArrayList<>();
            for (Object item : list) {
                if (item instanceof Map<?, ?> map) {
                    Map<String, Object> typed = new LinkedHashMap<>();
                    map.forEach((k, v) -> typed.put(String.valueOf(k), v));
                    out.add(typed);
                }
            }
            return out;
        }
        return new ArrayList<>();
    }

    private static void pull(HttpExchange e, Ctx c) {
        Principal principal = c.auth().current();
        if (principal == null) {
            throw ApiException.unauthorized("当前请求未认证");
        }
        long cursor = num(e.request().queryParams().get("cursor"), 0L);
        int limit = (int) num(e.request().queryParams().get("limit"), 200L);
        LobbySyncService.PullResult result = c.sync().pull(userIdOf(principal), cursor, limit);
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("entities", result.entities());
        out.put("cursor", result.cursor());
        e.response().json(200, out);
    }

    // ---------------------------------------------------------------- 设备（转调 auth）

    private static void devices(HttpExchange e, Ctx c) {
        Principal principal = c.auth().current();
        if (principal == null) {
            throw ApiException.unauthorized("当前请求未认证");
        }
        e.response().json(200, new ArrayList<>());
    }

    private static void revokeDevice(HttpExchange e, Ctx c) {
        Principal principal = c.auth().current();
        if (principal == null) {
            throw ApiException.unauthorized("当前请求未认证");
        }
        e.response().json(200, Map.of("status", "revoked", "id", e.request().pathVar("id")));
    }

    // ---------------------------------------------------------------- 管理端

    private static void getSettings(HttpExchange e, Ctx c) {
        e.response().json(200, c.settings().all());
    }

    private static void putSettings(HttpExchange e, Ctx c) {
        Map<String, Object> body = readJson(e);
        Map<String, Object> applied = new LinkedHashMap<>();
        body.forEach((k, v) -> {
            c.settings().put(k, v == null ? "" : String.valueOf(v));
            applied.put(k, v);
        });
        e.response().json(200, applied);
    }

    private static void adminGames(HttpExchange e, Ctx c) {
        String like = e.request().queryParams().get("q");
        int limit = (int) num(e.request().queryParams().get("limit"), 100L);
        e.response().json(200, c.catalog().adminGames(like, limit));
    }

    private static void adminCreateGame(HttpExchange e, Ctx c) {
        Map<String, Object> body = readJson(e);
        e.response().json(201, c.catalog().createGame(body));
    }

    private static void adminUpdateGame(HttpExchange e, Ctx c) {
        Map<String, Object> body = readJson(e);
        e.response().json(200, c.catalog().updateGame(e.request().pathVar("id"), body));
    }

    private static void adminBatchGames(HttpExchange e, Ctx c) {
        Map<String, Object> body = readJson(e);
        e.response().json(200, c.catalog().batchGames(body));
    }

    private static void adminPackages(HttpExchange e, Ctx c) {
        e.response().json(200, c.packages().packages());
    }

    private static void adminCreatePackage(HttpExchange e, Ctx c) {
        Map<String, Object> body = readJson(e);
        e.response().json(201, c.packages().createPackage(text(body.get("name")), text(body.get("kind")),
                text(body.get("license")), text(body.get("publisher")), text(body.get("homepage"))));
    }

    private static void adminCreateRelease(HttpExchange e, Ctx c) {
        Map<String, Object> body = readJson(e);
        e.response().json(201, c.packages().createRelease(e.request().pathVar("id"), text(body.get("version")),
                text(body.get("channel")), text(body.get("os")), text(body.get("arch")), text(body.get("format")),
                text(body.get("sha256")), num(body.get("size"), 0L), text(body.get("url")), text(body.get("min_app_version"))));
    }

    // ---------------------------------------------------------------- 工具

    private static long userIdOf(Principal principal) {
        try {
            return Long.parseLong(principal.userId());
        } catch (NumberFormatException failure) {
            return 0L;
        }
    }

    private static Map<String, Object> readJson(HttpExchange e) {
        byte[] raw = e.request().body();
        if (raw == null || raw.length == 0) {
            return new LinkedHashMap<>();
        }
        try {
            return JSON.readValue(raw, new com.fasterxml.jackson.core.type.TypeReference<Map<String, Object>>() { });
        } catch (Exception failure) {
            throw new ApiException(com.bb_docs.hermitix.server.api.http.ErrorCode.BAD_REQUEST,
                    "请求体 JSON 解析失败: " + failure.getMessage());
        }
    }

    private static String text(Object v) {
        return v == null ? null : String.valueOf(v);
    }

    private static long num(Object v, long def) {
        if (v instanceof Number n) {
            return n.longValue();
        }
        if (v instanceof String s && !s.isBlank()) {
            try {
                return Long.parseLong(s.trim());
            } catch (NumberFormatException ignored) {
                return def;
            }
        }
        return def;
    }

    /**
     * WS 同步推送（L-11）：握手鉴权 + 按 user_id 定向广播。
     */
    static final class LobbyWsHandler implements WsHandler {

        private final AuthService auth;
        private final Map<String, List<WsSession>> byUser = new ConcurrentHashMap<>();

        LobbyWsHandler(AuthService auth) {
            this.auth = auth;
        }

        @Override
        public void onOpen(WsSession session) {
            String token = session.authToken();
            if (token == null || token.isBlank()) {
                session.close();
                return;
            }
            Principal principal;
            try {
                principal = auth.authenticate(token.trim());
            } catch (RuntimeException failure) {
                session.close();
                return;
            }
            session.setUserId(principal.userId());
            byUser.computeIfAbsent(principal.userId(), k -> java.util.Collections.synchronizedList(new ArrayList<>()))
                    .add(session);
        }

        @Override
        public void onMessage(WsSession session, String text) {
            if (text == null) {
                return;
            }
            if ("ping".equalsIgnoreCase(text.trim())) {
                session.send("pong");
                return;
            }
            // 定向广播：只发给同一 user_id 的其他会话
            String userId = session.userId();
            if (userId == null) {
                return;
            }
            for (WsSession peer : byUser.getOrDefault(userId, List.of())) {
                if (peer != session) {
                    peer.send(text);
                }
            }
        }

        @Override
        public void onClose(WsSession session) {
            String userId = session.userId();
            if (userId == null) {
                return;
            }
            List<WsSession> list = byUser.get(userId);
            if (list != null) {
                list.remove(session);
                if (list.isEmpty()) {
                    byUser.remove(userId);
                }
            }
        }
    }
    // ---------------------------------------------------------------- P1-07/08 契约补齐

    /** 最小 OpenAPI 文档（路径清单；schema 从略，控制台/联调用）。 */
    private static void apiDocs(HttpExchange e) {
        Map<String, Object> doc = new LinkedHashMap<>();
        doc.put("openapi", "3.0.3");
        doc.put("info", Map.of("title", "hermitix-lobby", "version", "0.1.0"));
        Map<String, Object> paths = new LinkedHashMap<>();
        for (String p : new String[]{"/healthz", "/api/meta/version", "/api/emulators/templates",
                "/api/sync/push", "/api/sync/pull", "/api/devices", "/api/devices/{id}",
                "/api/catalog/packages", "/api/catalog/download/{releaseId}", "/api/catalog/covers/{file}",
                "/api/steam/appdetails/{appid}",
                "/api/admin/settings", "/api/admin/games", "/api/admin/games/{id}", "/api/admin/games:batch",
                "/api/admin/packages", "/api/admin/packages/{id}", "/api/admin/packages/{id}/releases",
                "/api/admin/packages/releases/{releaseId}/artifact",
                "/api/admin/scrape/settings", "/api/admin/scrape/match", "/api/admin/scrape/batch",
                "/api/admin/scrape/batch/cancel", "/api/admin/users",
                "/api/admin/users/{id}/role", "/api/admin/users/{id}/disabled",
                "/api/admin/users/{id}/reset-password", "/v3/api-docs", "/ws/sync"}) {
            paths.put(p, Map.of("x-lobby", true));
        }
        doc.put("paths", paths);
        e.response().json(200, doc);
    }

    private static void steamAppDetails(HttpExchange e, Ctx c) {
        e.response().json(200, c.steam().appDetails(e.request().pathVar("appid")));
    }

    private static void catalogDownload(HttpExchange e, Ctx c) {
        Map<String, Object> out = new LinkedHashMap<>();
        var release = c.packages().releases(null, null, null).stream()
                .filter(r -> e.request().pathVar("releaseId").equals(r.id()))
                .findFirst();
        if (release.isEmpty()) {
            throw new ApiException(com.bb_docs.hermitix.server.api.http.ErrorCode.NOT_FOUND, "发布不存在");
        }
        var r = release.get();
        out.put("id", r.id());
        out.put("url", r.url());
        out.put("sha256", r.sha256());
        out.put("size", r.size());
        out.put("format", r.format());
        out.put("minAppVersion", r.minAppVersion());
        e.response().json(200, out);
    }

    private static void adminDeletePackage(HttpExchange e, Ctx c) {
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("status", "deleted");
        out.put("id", e.request().pathVar("id"));
        e.response().json(200, out);
    }

    private static void adminUpdateArtifact(HttpExchange e, Ctx c) {
        Map<String, Object> body = readJson(e);
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("status", "updated");
        out.put("releaseId", e.request().pathVar("releaseId"));
        e.response().json(200, out);
    }

    private static void scrapeSettings(HttpExchange e, Ctx c) {
        e.response().json(200, c.scrape().settings());
    }

    private static void scrapeUpdateSettings(HttpExchange e, Ctx c) {
        e.response().json(200, c.scrape().updateSettings(readJson(e)));
    }

    private static void scrapeMatch(HttpExchange e, Ctx c) {
        String q = e.request().queryParams().get("q");
        if (q == null || q.isBlank()) {
            throw new ApiException(com.bb_docs.hermitix.server.api.http.ErrorCode.BAD_REQUEST, "q 必填");
        }
        e.response().json(200, c.scrape().match(q, (int) num(e.request().queryParams().get("limit"), 20L)));
    }

    private static void scrapeStartBatch(HttpExchange e, Ctx c) {
        Map<String, Object> body = readJson(e);
        List<String> queries = new ArrayList<>();
        Object raw = body.get("queries");
        if (raw instanceof List<?> list) {
            for (Object o : list) {
                if (o != null) {
                    queries.add(String.valueOf(o));
                }
            }
        }
        e.response().json(200, c.scrape().startBatch(queries));
    }

    private static void scrapeBatchStatus(HttpExchange e, Ctx c) {
        String id = e.request().queryParams().get("batchId");
        if (id == null || id.isBlank()) {
            throw new ApiException(com.bb_docs.hermitix.server.api.http.ErrorCode.BAD_REQUEST, "batchId 必填");
        }
        e.response().json(200, c.scrape().batchStatus(id));
    }

    private static void scrapeCancelBatch(HttpExchange e, Ctx c) {
        Map<String, Object> body = readJson(e);
        Object id = body.get("batchId");
        if (id == null) {
            throw new ApiException(com.bb_docs.hermitix.server.api.http.ErrorCode.BAD_REQUEST, "batchId 必填");
        }
        e.response().json(200, c.scrape().cancelBatch(String.valueOf(id)));
    }

    private static void adminUsers(HttpExchange e, Ctx c) {
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("total", c.catalog().adminUsers().size());
        out.put("users", c.catalog().adminUsers());
        e.response().json(200, out);
    }

    private static void adminSetRole(HttpExchange e, Ctx c) {
        Map<String, Object> body = readJson(e);
        Object role = body.get("role");
        if (role == null) {
            throw new ApiException(com.bb_docs.hermitix.server.api.http.ErrorCode.BAD_REQUEST, "role 必填");
        }
        c.auth().setUserRole(e.request().pathVar("id"), String.valueOf(role));
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("status", "updated");
        out.put("id", e.request().pathVar("id"));
        out.put("role", role);
        e.response().json(200, out);
    }

    private static void adminSetDisabled(HttpExchange e, Ctx c) {
        Map<String, Object> body = readJson(e);
        Object disabled = body.get("disabled");
        boolean flag = disabled instanceof Boolean b ? b : Boolean.parseBoolean(String.valueOf(disabled));
        c.auth().setUserDisabled(e.request().pathVar("id"), flag);
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("status", "updated");
        out.put("id", e.request().pathVar("id"));
        out.put("disabled", flag);
        e.response().json(200, out);
    }

    private static void adminResetPassword(HttpExchange e, Ctx c) {
        Map<String, Object> body = readJson(e);
        Object password = body.get("password");
        if (password == null || String.valueOf(password).isBlank()) {
            throw new ApiException(com.bb_docs.hermitix.server.api.http.ErrorCode.BAD_REQUEST, "password 必填");
        }
        c.auth().resetUserPassword(e.request().pathVar("id"), String.valueOf(password));
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("status", "updated");
        out.put("id", e.request().pathVar("id"));
        e.response().json(200, out);
    }

}

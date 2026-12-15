package com.bb_docs.hermitix.lobby;

import com.bb_docs.hermitix.lobby.mapper.EmulatorTemplateMapper;
import com.bb_docs.hermitix.lobby.model.EmulatorTemplateRow;
import com.bb_docs.hermitix.lobby.service.LobbyCatalogService;
import com.bb_docs.hermitix.lobby.service.LobbyDeviceService;
import com.bb_docs.hermitix.lobby.service.LobbyEmulatorProfileService;
import com.bb_docs.hermitix.lobby.service.LobbyGameLibraryService;
import com.bb_docs.hermitix.lobby.service.LobbyPackageService;
import com.bb_docs.hermitix.lobby.service.LobbyRomService;
import com.bb_docs.hermitix.lobby.service.LobbyRoomService;
import com.bb_docs.hermitix.lobby.service.LobbyRoomWsHandler;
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
               LobbyScrapeService scrape, SteamProxyService steam,
               LobbyGameLibraryService library, LobbyDeviceService devices,
               LobbyRomService roms, LobbyRoomService rooms, LobbyRoomWsHandler roomWs,
               LobbyEmulatorProfileService profiles) {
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

        // 设备（A7/A9：devices 表真实现，替代空壳）
        router.post("/api/devices/register", guard, e -> deviceRegister(e, c));
        router.get("/api/devices", guard, e -> devices(e, c));
        router.post("/api/devices/{id}/cache", guard, e -> deviceCache(e, c));
        router.delete("/api/devices/{id}", guard, e -> revokeDevice(e, c));

        // ---- 游戏域功能点（2026-12-15 契约二~七节）----
        // 游戏库（字面路径先于 {id} 参数路径注册）
        router.post("/api/games/import-steam", guard, e -> importSteam(e, c));
        router.post("/api/games/import-steam/batch", guard, e -> importSteamBatch(e, c));
        router.get("/api/games", guard, e -> games(e, c));
        router.post("/api/games", guard, e -> createGame(e, c));
        router.get("/api/games/{id}", guard, e -> gameDetail(e, c));
        router.put("/api/games/{id}", guard, e -> updateGame(e, c));
        router.delete("/api/games/{id}", guard, e -> deleteGame(e, c));
        router.post("/api/games/{id}/status", guard, e -> gameStatus(e, c));
        router.post("/api/games/{id}/play", guard, e -> gamePlay(e, c));
        // ROM 托管（B10/B11/B12）
        router.post("/api/games/{id}/rom", guard, e -> romUpload(e, c));
        router.get("/api/games/{id}/rom", guard, e -> romInfo(e, c));
        router.get("/api/games/{id}/rom/verify", guard, e -> romVerify(e, c));
        router.delete("/api/games/{id}/rom", guard, e -> romDelete(e, c));
        // 收藏与标签（B6）
        router.get("/api/favorites", guard, e -> favoritesList(e, c));
        router.post("/api/games/{id}/favorite", guard, e -> favoriteAdd(e, c));
        router.delete("/api/games/{id}/favorite", guard, e -> favoriteRemove(e, c));
        router.get("/api/tags", guard, e -> tagsList(e, c));
        router.post("/api/tags", guard, e -> tagCreate(e, c));
        router.put("/api/tags/{id}", guard, e -> tagUpdate(e, c));
        router.delete("/api/tags/{id}", guard, e -> tagDelete(e, c));
        router.post("/api/games/{id}/tags", guard, e -> tagBind(e, c));
        router.delete("/api/games/{id}/tags/{tagId}", guard, e -> tagUnbind(e, c));
        // 模拟器模板 releases 与我的 profiles（A1/A2/A3/A4/A6/A8/A11）
        router.get("/api/emulators/templates/{id}/releases", guard, e -> templateReleases(e, c));
        router.post("/api/emulator-profiles/from-template", guard, e -> profileFromTemplate(e, c));
        router.get("/api/emulator-profiles", guard, e -> profilesList(e, c));
        router.post("/api/emulator-profiles", guard, e -> profileCreate(e, c));
        router.put("/api/emulator-profiles/{id}", guard, e -> profileUpdate(e, c));
        router.delete("/api/emulator-profiles/{id}", guard, e -> profileDelete(e, c));
        router.post("/api/emulator-profiles/{id}/dry-run", guard, e -> profileDryRun(e, c));
        // 房间与联机（C1-C8）
        router.post("/api/rooms", guard, e -> roomCreate(e, c));
        router.get("/api/rooms", guard, e -> roomsList(e, c));
        router.get("/api/rooms/{code}", guard, e -> roomDetail(e, c));
        router.post("/api/rooms/{code}/join", guard, e -> roomJoin(e, c));
        router.post("/api/rooms/{code}/leave", guard, e -> roomLeave(e, c));
        router.post("/api/rooms/{code}/kick", guard, e -> roomKick(e, c));
        router.post("/api/rooms/{code}/ready", guard, e -> roomReady(e, c));
        router.post("/api/rooms/{code}/heartbeat", guard, e -> roomHeartbeat(e, c));
        router.post("/api/rooms/{code}/end", guard, e -> roomEnd(e, c));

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
        // 游戏域管理侧（A7 覆盖矩阵 / A8 模板绑定）
        router.get("/api/admin/devices/coverage", admin, e -> adminDeviceCoverage(e, c));
        router.put("/api/admin/emulators/templates/{id}/package", admin, e -> adminBindTemplatePackage(e, c));

        router.ws("/ws/sync", new LobbyWsHandler(c.auth()));
        router.ws("/ws/room", c.roomWs());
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
        // A11：每项追加 releaseCount=int（绑定 package 的 release 数；0=无对应平台版本，推荐依据）
        List<Map<String, Object>> out = new ArrayList<>();
        for (EmulatorTemplateRow row : c.templates().selectFiltered(os, arch)) {
            Map<String, Object> item = new LinkedHashMap<>();
            item.put("id", row.id());
            item.put("name", row.name());
            item.put("systemName", row.systemName());
            item.put("backend", row.backend());
            item.put("os", row.os());
            item.put("arch", row.arch());
            item.put("argsTemplate", row.argsTemplate());
            item.put("romExtensions", row.romExtensions());
            item.put("launchMode", row.launchMode());
            item.put("releaseCount", (int) c.packages().releaseCountByTemplate(row.id()));
            out.add(item);
        }
        e.response().json(200, out);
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

    // ---------------------------------------------------------------- 设备（A7/A9，devices 表真实现）

    private static void devices(HttpExchange e, Ctx c) {
        Principal principal = requirePrincipal(c);
        e.response().json(200, c.devices().list(userIdOf(principal)));
    }

    private static void deviceRegister(HttpExchange e, Ctx c) {
        Principal principal = requirePrincipal(c);
        e.response().json(201, c.devices().register(userIdOf(principal), readJson(e)));
    }

    @SuppressWarnings("unchecked")
    private static void deviceCache(HttpExchange e, Ctx c) {
        Principal principal = requirePrincipal(c);
        Map<String, Object> body = readJson(e);
        List<Map<String, Object>> cores = new ArrayList<>();
        if (body.get("cores") instanceof List<?> list) {
            for (Object item : list) {
                if (item instanceof Map<?, ?> map) {
                    Map<String, Object> typed = new LinkedHashMap<>();
                    ((Map<String, Object>) map).forEach((k, v) -> typed.put(String.valueOf(k), v));
                    cores.add(typed);
                }
            }
        }
        e.response().json(200, c.devices().reportCache(userIdOf(principal), e.request().pathVar("id"), cores));
    }

    private static void revokeDevice(HttpExchange e, Ctx c) {
        Principal principal = requirePrincipal(c);
        e.response().json(200, c.devices().delete(userIdOf(principal), e.request().pathVar("id")));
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

    // ---------------------------------------------------------------- 游戏域：游戏库（契约二节）

    private static Principal requirePrincipal(Ctx c) {
        Principal principal = c.auth().current();
        if (principal == null) {
            throw ApiException.unauthorized("当前请求未认证");
        }
        return principal;
    }

    private static void games(HttpExchange e, Ctx c) {
        Principal principal = requirePrincipal(c);
        Map<String, String> q = e.request().queryParams();
        Boolean favorite = null;
        String favoriteRaw = q.get("favorite");
        if (favoriteRaw != null && !favoriteRaw.isBlank()) {
            favorite = Boolean.parseBoolean(favoriteRaw.trim());
        }
        int limit = (int) num(q.get("limit"), 100L);
        int offset = (int) num(q.get("offset"), 0L);
        e.response().json(200, c.library().library(userIdOf(principal), q.get("system"), q.get("status"),
                q.get("source"), favorite, q.get("q"), limit, offset));
    }

    private static void gameDetail(HttpExchange e, Ctx c) {
        Principal principal = requirePrincipal(c);
        e.response().json(200, c.library().detail(userIdOf(principal), e.request().pathVar("id")));
    }

    private static void createGame(HttpExchange e, Ctx c) {
        Principal principal = requirePrincipal(c);
        e.response().json(201, c.library().create(userIdOf(principal), readJson(e)));
    }

    private static void updateGame(HttpExchange e, Ctx c) {
        Principal principal = requirePrincipal(c);
        boolean admin = principal.hasPermission("auth:user:manage");
        e.response().json(200, c.library().update(userIdOf(principal), admin, e.request().pathVar("id"), readJson(e)));
    }

    private static void deleteGame(HttpExchange e, Ctx c) {
        Principal principal = requirePrincipal(c);
        boolean admin = principal.hasPermission("auth:user:manage");
        e.response().json(200, c.library().delete(userIdOf(principal), admin, e.request().pathVar("id")));
    }

    private static void gameStatus(HttpExchange e, Ctx c) {
        Principal principal = requirePrincipal(c);
        e.response().json(200, c.library().setStatus(userIdOf(principal), e.request().pathVar("id"),
                text(readJson(e).get("status"))));
    }

    private static void gamePlay(HttpExchange e, Ctx c) {
        Principal principal = requirePrincipal(c);
        long seconds = num(readJson(e).get("seconds"), 0L);
        e.response().json(200, c.library().recordPlay(userIdOf(principal), e.request().pathVar("id"), seconds));
    }

    private static void importSteam(HttpExchange e, Ctx c) {
        Principal principal = requirePrincipal(c);
        Map<String, Object> body = readJson(e);
        Object appidOrUrl = body.get("appid") != null ? body.get("appid") : body.get("url");
        e.response().json(200, c.library().importSteam(userIdOf(principal), appidOrUrl));
    }

    private static void importSteamBatch(HttpExchange e, Ctx c) {
        Principal principal = requirePrincipal(c);
        Map<String, Object> body = readJson(e);
        List<String> appids = new ArrayList<>();
        if (body.get("appids") instanceof List<?> list) {
            for (Object item : list) {
                if (item != null) {
                    appids.add(String.valueOf(item));
                }
            }
        }
        e.response().json(200, c.library().importSteamBatch(userIdOf(principal), appids));
    }

    // ---------------------------------------------------------------- 游戏域：ROM 托管（契约六节）

    private static void romUpload(HttpExchange e, Ctx c) {
        Principal principal = requirePrincipal(c);
        Map<String, String> q = e.request().queryParams();
        String sha256 = firstNonNull(q.get("sha256"), e.request().header("X-Sha256"));
        String sizeRaw = firstNonNull(q.get("size"), e.request().header("X-Size"));
        String fileName = firstNonNull(q.get("filename"), e.request().header("X-Filename"));
        Long size = null;
        if (sizeRaw != null && !sizeRaw.isBlank()) {
            try {
                size = Long.parseLong(sizeRaw.trim());
            } catch (NumberFormatException failure) {
                throw new ApiException(com.bb_docs.hermitix.server.api.http.ErrorCode.BAD_REQUEST, "size 必须为数字");
            }
        }
        byte[] body = e.request().body();
        e.response().json(200, c.roms().upload(userIdOf(principal), e.request().pathVar("id"), body, sha256, size, fileName));
    }

    private static void romInfo(HttpExchange e, Ctx c) {
        Principal principal = requirePrincipal(c);
        e.response().json(200, c.roms().romInfo(userIdOf(principal), e.request().pathVar("id")));
    }

    private static void romVerify(HttpExchange e, Ctx c) {
        Principal principal = requirePrincipal(c);
        e.response().json(200, c.roms().romVerify(userIdOf(principal), e.request().pathVar("id")));
    }

    private static void romDelete(HttpExchange e, Ctx c) {
        Principal principal = requirePrincipal(c);
        boolean admin = principal.hasPermission("auth:user:manage");
        e.response().json(200, c.roms().deleteRom(userIdOf(principal), admin, e.request().pathVar("id")));
    }

    // ---------------------------------------------------------------- 游戏域：收藏与标签（契约三节）

    private static void favoritesList(HttpExchange e, Ctx c) {
        Principal principal = requirePrincipal(c);
        e.response().json(200, c.library().favorites(userIdOf(principal)));
    }

    private static void favoriteAdd(HttpExchange e, Ctx c) {
        Principal principal = requirePrincipal(c);
        e.response().json(200, c.library().favorite(userIdOf(principal), e.request().pathVar("id")));
    }

    private static void favoriteRemove(HttpExchange e, Ctx c) {
        Principal principal = requirePrincipal(c);
        e.response().json(200, c.library().unfavorite(userIdOf(principal), e.request().pathVar("id")));
    }

    private static void tagsList(HttpExchange e, Ctx c) {
        Principal principal = requirePrincipal(c);
        e.response().json(200, c.library().listTags(userIdOf(principal)));
    }

    private static void tagCreate(HttpExchange e, Ctx c) {
        Principal principal = requirePrincipal(c);
        Map<String, Object> body = readJson(e);
        e.response().json(201, c.library().createTag(userIdOf(principal), text(body.get("name")), text(body.get("color"))));
    }

    private static void tagUpdate(HttpExchange e, Ctx c) {
        Principal principal = requirePrincipal(c);
        Map<String, Object> body = readJson(e);
        e.response().json(200, c.library().updateTag(userIdOf(principal), e.request().pathVar("id"),
                text(body.get("name")), text(body.get("color"))));
    }

    private static void tagDelete(HttpExchange e, Ctx c) {
        Principal principal = requirePrincipal(c);
        e.response().json(200, c.library().deleteTag(userIdOf(principal), e.request().pathVar("id")));
    }

    private static void tagBind(HttpExchange e, Ctx c) {
        Principal principal = requirePrincipal(c);
        String tagId = text(readJson(e).get("tagId"));
        if (tagId == null || tagId.isBlank()) {
            throw new ApiException(com.bb_docs.hermitix.server.api.http.ErrorCode.BAD_REQUEST, "tagId 必填");
        }
        e.response().json(200, c.library().bindTag(userIdOf(principal), e.request().pathVar("id"), tagId));
    }

    private static void tagUnbind(HttpExchange e, Ctx c) {
        Principal principal = requirePrincipal(c);
        e.response().json(200, c.library().unbindTag(userIdOf(principal), e.request().pathVar("id"),
                e.request().pathVar("tagId")));
    }

    // ---------------------------------------------------------------- 游戏域：模拟器 profiles（契约四节）

    private static void templateReleases(HttpExchange e, Ctx c) {
        requirePrincipal(c);
        e.response().json(200, c.packages().releasesByTemplate(e.request().pathVar("id")));
    }

    private static void profilesList(HttpExchange e, Ctx c) {
        Principal principal = requirePrincipal(c);
        e.response().json(200, c.profiles().list(userIdOf(principal)));
    }

    private static void profileCreate(HttpExchange e, Ctx c) {
        Principal principal = requirePrincipal(c);
        e.response().json(201, c.profiles().create(userIdOf(principal), readJson(e)));
    }

    private static void profileUpdate(HttpExchange e, Ctx c) {
        Principal principal = requirePrincipal(c);
        e.response().json(200, c.profiles().update(userIdOf(principal), e.request().pathVar("id"), readJson(e)));
    }

    private static void profileDelete(HttpExchange e, Ctx c) {
        Principal principal = requirePrincipal(c);
        e.response().json(200, c.profiles().delete(userIdOf(principal), e.request().pathVar("id")));
    }

    private static void profileFromTemplate(HttpExchange e, Ctx c) {
        Principal principal = requirePrincipal(c);
        Map<String, Object> body = readJson(e);
        String templateId = text(body.get("templateId"));
        if (templateId == null || templateId.isBlank()) {
            throw new ApiException(com.bb_docs.hermitix.server.api.http.ErrorCode.BAD_REQUEST, "templateId 必填");
        }
        e.response().json(201, c.profiles().fromTemplate(userIdOf(principal), templateId,
                text(body.get("name")), text(body.get("executablePath"))));
    }

    private static void profileDryRun(HttpExchange e, Ctx c) {
        Principal principal = requirePrincipal(c);
        Map<String, Object> body = readJson(e);
        e.response().json(200, c.profiles().dryRun(userIdOf(principal), e.request().pathVar("id"),
                text(body.get("romPath")), text(body.get("corePath"))));
    }

    // ---------------------------------------------------------------- 游戏域：房间与联机（契约七节 REST）

    private static void roomCreate(HttpExchange e, Ctx c) {
        Principal principal = requirePrincipal(c);
        Map<String, Object> body = readJson(e);
        e.response().json(201, c.rooms().create(userIdOf(principal), text(body.get("gameId")), text(body.get("systemName"))));
    }

    private static void roomsList(HttpExchange e, Ctx c) {
        Principal principal = requirePrincipal(c);
        e.response().json(200, c.rooms().listMine(userIdOf(principal)));
    }

    private static void roomDetail(HttpExchange e, Ctx c) {
        Principal principal = requirePrincipal(c);
        e.response().json(200, c.rooms().detail(userIdOf(principal), e.request().pathVar("code")));
    }

    private static void roomJoin(HttpExchange e, Ctx c) {
        Principal principal = requirePrincipal(c);
        e.response().json(200, c.rooms().join(userIdOf(principal), e.request().pathVar("code")));
    }

    private static void roomLeave(HttpExchange e, Ctx c) {
        Principal principal = requirePrincipal(c);
        e.response().json(200, c.rooms().leave(userIdOf(principal), e.request().pathVar("code")));
    }

    private static void roomKick(HttpExchange e, Ctx c) {
        Principal principal = requirePrincipal(c);
        Object target = readJson(e).get("userId");
        if (target == null) {
            throw new ApiException(com.bb_docs.hermitix.server.api.http.ErrorCode.BAD_REQUEST, "userId 必填");
        }
        e.response().json(200, c.rooms().kick(userIdOf(principal), e.request().pathVar("code"), num(target, -1L)));
    }

    private static void roomReady(HttpExchange e, Ctx c) {
        Principal principal = requirePrincipal(c);
        Object ready = readJson(e).get("ready");
        boolean flag = ready instanceof Boolean b ? b : Boolean.parseBoolean(String.valueOf(ready));
        e.response().json(200, c.rooms().ready(userIdOf(principal), e.request().pathVar("code"), flag));
    }

    private static void roomHeartbeat(HttpExchange e, Ctx c) {
        Principal principal = requirePrincipal(c);
        e.response().json(200, c.rooms().heartbeat(userIdOf(principal), e.request().pathVar("code")));
    }

    private static void roomEnd(HttpExchange e, Ctx c) {
        Principal principal = requirePrincipal(c);
        e.response().json(200, c.rooms().end(userIdOf(principal), e.request().pathVar("code")));
    }

    // ---------------------------------------------------------------- 游戏域：管理侧新增

    private static void adminDeviceCoverage(HttpExchange e, Ctx c) {
        e.response().json(200, c.devices().coverage());
    }

    private static void adminBindTemplatePackage(HttpExchange e, Ctx c) {
        String packageId = text(readJson(e).get("packageId"));
        if (packageId == null || packageId.isBlank()) {
            throw new ApiException(com.bb_docs.hermitix.server.api.http.ErrorCode.BAD_REQUEST, "packageId 必填");
        }
        String templateId = e.request().pathVar("id");
        c.packages().bindTemplate(packageId, templateId);
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("status", "updated");
        out.put("templateId", templateId);
        out.put("packageId", packageId);
        e.response().json(200, out);
    }

    private static String firstNonNull(String first, String second) {
        return first != null ? first : second;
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
                "/api/emulators/templates/{id}/releases",
                "/api/sync/push", "/api/sync/pull",
                "/api/devices", "/api/devices/register", "/api/devices/{id}", "/api/devices/{id}/cache",
                "/api/catalog/packages", "/api/catalog/download/{releaseId}", "/api/catalog/covers/{file}",
                "/api/steam/appdetails/{appid}",
                // 游戏域功能点（2026-12-15 契约）
                "/api/games", "/api/games/{id}", "/api/games/{id}/status", "/api/games/{id}/play",
                "/api/games/import-steam", "/api/games/import-steam/batch",
                "/api/games/{id}/rom", "/api/games/{id}/rom/verify",
                "/api/favorites", "/api/games/{id}/favorite", "/api/tags", "/api/tags/{id}",
                "/api/games/{id}/tags", "/api/games/{id}/tags/{tagId}",
                "/api/emulator-profiles", "/api/emulator-profiles/{id}",
                "/api/emulator-profiles/from-template", "/api/emulator-profiles/{id}/dry-run",
                "/api/rooms", "/api/rooms/{code}", "/api/rooms/{code}/join", "/api/rooms/{code}/leave",
                "/api/rooms/{code}/kick", "/api/rooms/{code}/ready", "/api/rooms/{code}/heartbeat",
                "/api/rooms/{code}/end",
                "/api/admin/settings", "/api/admin/games", "/api/admin/games/{id}", "/api/admin/games:batch",
                "/api/admin/packages", "/api/admin/packages/{id}", "/api/admin/packages/{id}/releases",
                "/api/admin/packages/releases/{releaseId}/artifact",
                "/api/admin/devices/coverage", "/api/admin/emulators/templates/{id}/package",
                "/api/admin/scrape/settings", "/api/admin/scrape/match", "/api/admin/scrape/batch",
                "/api/admin/scrape/batch/cancel", "/api/admin/users",
                "/api/admin/users/{id}/role", "/api/admin/users/{id}/disabled",
                "/api/admin/users/{id}/reset-password", "/v3/api-docs", "/ws/sync", "/ws/room"}) {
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

    /** 契约八节空壳修复：真删 package 行 + 级联 releases。 */
    private static void adminDeletePackage(HttpExchange e, Ctx c) {
        String id = e.request().pathVar("id");
        c.packages().deletePackage(id);
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("status", "deleted");
        out.put("id", id);
        e.response().json(200, out);
    }

    /** 契约八节空壳修复：真更新 release 的 url/sha256/size/format（body 字段，null 不改）。 */
    private static void adminUpdateArtifact(HttpExchange e, Ctx c) {
        Map<String, Object> body = readJson(e);
        String releaseId = e.request().pathVar("releaseId");
        Object size = body.get("size");
        var updated = c.packages().updateReleaseArtifact(releaseId,
                text(body.get("url")), text(body.get("sha256")),
                size == null ? null : num(size, 0L), text(body.get("format")));
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("status", "updated");
        out.put("releaseId", releaseId);
        out.put("url", updated.url());
        out.put("sha256", updated.sha256());
        out.put("size", updated.size());
        out.put("format", updated.format());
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

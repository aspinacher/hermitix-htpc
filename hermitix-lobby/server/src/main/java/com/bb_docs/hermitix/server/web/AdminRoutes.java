package com.bb_docs.hermitix.server.web;

import com.bb_docs.hermitix.server.auth.Argon2Hasher;
import com.bb_docs.hermitix.server.db.Devices;
import com.bb_docs.hermitix.server.db.Games;
import com.bb_docs.hermitix.server.db.RefreshTokens;
import com.bb_docs.hermitix.server.db.SyncJournal;
import com.bb_docs.hermitix.server.db.Settings;
import com.bb_docs.hermitix.server.db.Users;
import com.bb_docs.hermitix.server.http.ApiException;
import com.bb_docs.hermitix.server.http.Ctx;
import com.bb_docs.hermitix.server.http.Json;
import com.bb_docs.hermitix.server.http.Router;
import java.security.SecureRandom;
import java.util.List;
import java.util.Map;

/// 管理员控制台：注册开关 + 用户管理（角色/禁用/重置密码）。
public final class AdminRoutes {
    private AdminRoutes() {}

    private static final Argon2Hasher HASHER = new Argon2Hasher();
    private static void requireAdmin(Ctx ctx) {
        String userId = ctx.attr("userId", String.class);
        var user = Users.findById(userId);
        if (user == null || !"admin".equals(user.role())) {
            throw ApiException.forbidden();
        }
    }

    private static Users.UserRow requireUser(String id) {
        var u = Users.findById(id);
        if (u == null) throw ApiException.notFound("user not found");
        return u;
    }

    /// admin 端点：auth 中间件（未认证 401）+ 方法内 requireAdmin（非管理员 403）双层。
    public static void register(Router router, List<Router.Middleware> auth) {
        router.get("/api/admin/settings", auth, AdminRoutes::getSettings);
        router.put("/api/admin/settings", auth, AdminRoutes::putSettings);
        router.get("/api/admin/users", auth, AdminRoutes::users);
        router.put("/api/admin/users/{id}/role", auth, AdminRoutes::changeRole);
        router.put("/api/admin/users/{id}/disabled", auth, AdminRoutes::setDisabled);
        router.post("/api/admin/users/{id}/reset-password", auth, AdminRoutes::resetPassword);
        // 游戏目录台（C1d，目录中心批次）
        router.get("/api/admin/games", auth, AdminRoutes::listGames);
        router.post("/api/admin/games", auth, AdminRoutes::createGame);
        router.put("/api/admin/games/{id}", auth, AdminRoutes::updateGame);
        router.post("/api/admin/games:batch", auth, AdminRoutes::importGames);
    }

    public static void getSettings(Ctx ctx) {
        requireAdmin(ctx);
        ctx.json(200, Map.of("registrationOpen", Settings.registrationOpen()));
    }

    record UpdateSettings(boolean registrationOpen) {}

    public static void putSettings(Ctx ctx) {
        requireAdmin(ctx);
        var body = Json.read(ctx.body, UpdateSettings.class);
        Settings.setRegistrationOpen(body.registrationOpen());
        ctx.json(200, Map.of("registrationOpen", body.registrationOpen()));
    }

    public static void users(Ctx ctx) {
        requireAdmin(ctx);
        var rows = Users.listAll().stream()
                .map(u -> Map.of("id", u.id(), "username", u.username(),
                        "email", u.email() == null ? "" : u.email(),
                        "displayName", u.displayName() == null ? "" : u.displayName(),
                        "role", u.role(), "disabled", u.disabled(), "createdAt", u.createdAt()))
                .toList();
        ctx.json(200, Map.of("users", rows));
    }

    record RoleBody(String role) {}

    public static void changeRole(Ctx ctx) {
        requireAdmin(ctx);
        var actor = Users.findById(ctx.attr("userId", String.class));
        var body = Json.read(ctx.body, RoleBody.class);
        String role = body.role();
        if (!"admin".equals(role) && !"user".equals(role)) throw ApiException.validation("role must be admin or user");
        var target = requireUser(ctx.param("id"));
        if (actor != null && actor.id().equals(target.id()) && "user".equals(role)) {
            throw ApiException.badRequest("cannot demote yourself"); // SPEC：自降级 400
        }
        Users.updateRole(target.id(), role);
        ctx.json(200, Map.of("id", target.id(), "role", role));
    }

    record DisabledBody(boolean disabled) {}

    public static void setDisabled(Ctx ctx) {
        requireAdmin(ctx);
        var actor = Users.findById(ctx.attr("userId", String.class));
        var body = Json.read(ctx.body, DisabledBody.class);
        var target = requireUser(ctx.param("id"));
        if (actor != null && actor.id().equals(target.id()) && body.disabled()) {
            throw ApiException.badRequest("cannot disable yourself"); // SPEC：自禁用 400
        }
        Users.setDisabled(target.id(), body.disabled());
        if (body.disabled()) {
            // 禁用即吊销该用户全部刷新令牌（存量 access token 到期自然失效，≤ accessTtl）
            RefreshTokens.revokeAllForUser(target.id());
        }
        ctx.json(200, Map.of("id", target.id(), "disabled", body.disabled()));
    }

    /// 12 位临时密码（去除易混字符 0/O/1/I/l），仅本次响应展示一次。
    static String generateTempPassword() {
        String alphabet = "ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnpqrstuvwxyz23456789";
        var rnd = new SecureRandom();
        StringBuilder sb = new StringBuilder();
        for (int i = 0; i < 12; i++) sb.append(alphabet.charAt(rnd.nextInt(alphabet.length())));
        return sb.toString();
    }

    public static void resetPassword(Ctx ctx) {
        requireAdmin(ctx);
        var target = requireUser(ctx.param("id"));
        String temp = generateTempPassword();
        Users.updatePasswordHash(target.id(), HASHER.hash(temp));
        // 重置后强制重新登录：吊销全部刷新令牌
        RefreshTokens.revokeAllForUser(target.id());
        ctx.json(200, Map.of("id", target.id(), "tempPassword", temp));
    }

    // ===== 游戏目录台（C1d，目录中心批次）=====

    public record GameBody(String title, String summary, String releaseDate, String coverUrl, Double rating) {}
    public record ImportBody(java.util.List<GameBody> games) {}

    private static Map<String, Object> gameJson(Games.Row g) {
        var m = new java.util.LinkedHashMap<String, Object>();
        m.put("id", g.id());
        m.put("title", g.title());
        m.put("normalizedTitle", g.normalizedTitle());
        m.put("summary", g.summary());
        m.put("releaseDate", g.releaseDate());
        m.put("coverUrl", g.coverUrl());
        m.put("rating", g.rating());
        m.put("version", g.version());
        return m;
    }

    /// journal payload（客户端增量拉取后 LWW 落库；字段与同步 push 同名）。
    private static String gameJournalPayload(Games.Row g) {
        var p = new java.util.LinkedHashMap<String, Object>();
        p.put("id", g.id());
        p.put("title", g.title());
        p.put("normalizedTitle", g.normalizedTitle());
        p.put("summary", g.summary());
        p.put("releaseDate", g.releaseDate());
        p.put("coverUrl", g.coverUrl());
        p.put("rating", g.rating());
        return Json.write(p);
    }

    private static String requireTitle(String title) {
        if (title == null || title.isBlank()) throw ApiException.validation("title must not be blank");
        return title.trim();
    }

    private static void requireValidDate(String releaseDate) {
        if (releaseDate != null && !releaseDate.isBlank() && !Games.validDate(releaseDate.trim())) {
            throw ApiException.validation("releaseDate must be a valid YYYY-MM-DD calendar date or empty");
        }
    }

    /// 目录列表（deleted=0；?q= 归一化标题模糊过滤，?limit= 默认 200 上限 1000）。
    public static void listGames(Ctx ctx) {
        requireAdmin(ctx);
        int limit;
        try {
            limit = Integer.parseInt(ctx.query("limit", "200"));
        } catch (NumberFormatException e) {
            limit = 200;
        }
        var rows = Games.listAdmin(ctx.query("q", ""), Math.max(1, Math.min(limit, 1000)));
        ctx.json(200, Map.of("games", rows.stream().map(AdminRoutes::gameJson).toList()));
    }

    /// 新建目录条目（全局，user_id NULL）+ journal 带全 payload 供客户端增量拉取建档。
    public static void createGame(Ctx ctx) {
        requireAdmin(ctx);
        var body = Json.read(ctx.body, GameBody.class);
        String title = requireTitle(body.title());
        requireValidDate(body.releaseDate());
        var row = Games.insertGlobal(title, title.toLowerCase(), body.summary(), body.releaseDate(), body.coverUrl(), body.rating());
        SyncJournal.append(ctx.attr("userId", String.class), "games", row.id(), "upsert", row.version(), gameJournalPayload(row));
        ctx.json(200, gameJson(row));
    }

    /// 编辑目录条目：版本自增 + journal，客户端按 LWW 应用（server-newer 胜出）。
    public static void updateGame(Ctx ctx) {
        requireAdmin(ctx);
        var body = Json.read(ctx.body, GameBody.class);
        String title = requireTitle(body.title());
        requireValidDate(body.releaseDate());
        var cur = Games.findById(ctx.param("id"));
        if (cur == null) throw ApiException.notFound("game not found");
        var row = Games.updateAdmin(cur.id(), title, title.toLowerCase(), body.summary(), body.releaseDate(), body.coverUrl(), body.rating());
        SyncJournal.append(ctx.attr("userId", String.class), "games", row.id(), "upsert", row.version(), gameJournalPayload(row));
        ctx.json(200, gameJson(row));
    }

    /// 批量导入（POST /api/admin/games:batch）：行已由客户端解析为结构化数据；
    /// 空标题/批内重复（归一化标题）/非法日期行跳过并计数，不中断整批。
    public static void importGames(Ctx ctx) {
        requireAdmin(ctx);
        var body = Json.read(ctx.body, ImportBody.class);
        var rows = body.games() == null ? java.util.List.<Games.ImportRow>of()
                : body.games().stream()
                        .map(g -> new Games.ImportRow(g.title(), g.summary(), g.releaseDate(), g.coverUrl(), g.rating()))
                        .toList();
        var result = Games.importBatch(rows);
        String userId = ctx.attr("userId", String.class);
        for (var row : result.rows()) {
            SyncJournal.append(userId, "games", row.id(), "upsert", row.version(), gameJournalPayload(row));
        }
        ctx.json(200, Map.of("imported", result.imported(), "skipped", result.skipped(),
                "games", result.rows().stream().map(AdminRoutes::gameJson).toList()));
    }
}
package com.bb_docs.hermitix.server.web;

import com.bb_docs.hermitix.server.auth.Argon2Hasher;
import com.bb_docs.hermitix.server.auth.JwtService;
import com.bb_docs.hermitix.server.config.Config;
import com.bb_docs.hermitix.server.db.Devices;
import com.bb_docs.hermitix.server.db.RefreshTokens;
import com.bb_docs.hermitix.server.db.Settings;
import com.bb_docs.hermitix.server.db.Users;
import com.bb_docs.hermitix.server.http.ApiException;
import com.bb_docs.hermitix.server.http.Ctx;
import com.bb_docs.hermitix.server.http.Json;
import com.bb_docs.hermitix.server.http.Router;
import java.util.Map;
import java.util.UUID;

/// 注册 / 登录 / 刷新 / 登出（username 为登录凭据；兼容期接受 email 字段）。
public final class AuthRoutes {
    private final JwtService jwt;
    private final Config cfg;
    private final Argon2Hasher hasher = new Argon2Hasher();

    public AuthRoutes(JwtService jwt, Config cfg) {
        this.jwt = jwt;
        this.cfg = cfg;
    }

    public void register(Router router) {
        router.post("/api/auth/register", this::register);
        router.post("/api/auth/login", this::login);
        router.post("/api/auth/refresh", this::refresh);
        router.post("/api/auth/logout", this::logout);
    }

    /// 兼容期请求体：username 优先，email 仅老客户端；email 仍写入（重置密码用）。
    record AuthBody(String username, String email, String password, String displayName, String deviceName) {}

    /// SPEC：3-24 字符，仅小写字母/数字/_/-（register 用；login 不校验字符集）。
    static String validUsername(String u) {
        if (u == null) return null;
        String t = u.trim();
        if (t.length() < 3 || t.length() > 24) return null;
        for (int i = 0; i < t.length(); i++) {
            char c = t.charAt(i);
            boolean ok = (c >= 'a' && c <= 'z') || (c >= '0' && c <= '9') || c == '_' || c == '-';
            if (!ok) return null;
        }
        return t;
    }

    private void register(Ctx ctx) {
        var body = Json.read(ctx.body, AuthBody.class);
        String username = validUsername(body.username() != null ? body.username() : body.email());
        if (username == null) throw ApiException.validation("username invalid (3-24, letters/digits/_/-)");
        if (body.password() == null || body.password().length() < 8) throw ApiException.validation("password too short");
        if (Users.usernameTaken(username)) throw new ApiException(409, "USERNAME_TAKEN", "username already exists");
        long count = Users.count();
        String role = count == 0 ? "admin" : "user";
        if (count > 0 && !Settings.registrationOpen()) {
            throw new ApiException(403, "REGISTRATION_CLOSED", "registration is closed by admin");
        }
        String id = UUID.randomUUID().toString();
        String hash = hasher.hash(body.password());
        String display = body.displayName() == null ? username : body.displayName();
        String email = (body.email() == null || body.email().isBlank()) ? null : body.email().trim();
        Users.insert(id, username, email, hash, display, role);
        respond(ctx, id, username, email, display, role, body.deviceName() == null ? "first-device" : body.deviceName());
    }

    private void login(Ctx ctx) {
        var body = Json.read(ctx.body, AuthBody.class);
        String who = body.username() != null && !body.username().isBlank() ? body.username().trim() : body.email();
        Users.UserRow user = who == null ? null : Users.findByUsername(who);
        if (user == null) user = who == null ? null : Users.findByEmail(who); // 兼容 email 登录
        if (user == null || !hasher.verify(body.password(), user.passwordHash())) {
            throw ApiException.unauthorized();
        }
        if (user.disabled()) {
            throw new ApiException(403, "ACCOUNT_DISABLED", "account disabled by admin");
        }
        respond(ctx, user.id(), user.username(), user.email(), user.displayName(), user.role(),
                body.deviceName() == null ? "device" : body.deviceName());
    }

    record RefreshBody(String refreshToken) {}

    private void refresh(Ctx ctx) {
        var body = Json.read(ctx.body, RefreshBody.class);
        if (body.refreshToken() == null) throw ApiException.unauthorized();
        String hash = Devices.sha256(body.refreshToken());
        Map<String, Object> row = RefreshTokens.findByHash(hash);
        if (row == null || ((Number) row.getOrDefault("revoked", 0)).intValue() == 1) throw ApiException.unauthorized();
        try {
            var expires = java.time.LocalDateTime.parse(String.valueOf(row.get("expires_at")));
            if (expires.isBefore(java.time.LocalDateTime.now())) throw ApiException.unauthorized();
        } catch (ApiException e) { throw e; } catch (Exception ignored) {}
        RefreshTokens.revoke(String.valueOf(row.get("id")));
        var user = Users.findById(String.valueOf(row.get("user_id")));
        if (user == null || user.disabled()) throw ApiException.unauthorized();
        respond(ctx, user.id(), user.username(), user.email(), user.displayName(), user.role(), String.valueOf(row.get("device_id")));
    }

    private void logout(Ctx ctx) {
        String auth = ctx.raw.headers().get("Authorization");
        String token = auth != null && auth.startsWith("Bearer ") ? auth.substring(7) : null;
        if (token == null) throw ApiException.unauthorized();
        var claims = jwt.verifyAccessToken(token);
        String deviceId = String.valueOf(claims.get("device"));
        Devices.revoke(String.valueOf(claims.getSubject()), deviceId);
        RefreshTokens.revokeAllForDevice(deviceId);
        ctx.noContent();
    }

    private void respond(Ctx ctx, String userId, String username, String email, String display, String role, String deviceName) {
        String deviceId = Devices.create(userId, deviceName);
        String access = jwt.issueAccessToken(userId, deviceId);
        String refresh = UUID.randomUUID().toString();
        String expires = java.time.LocalDateTime.now().plusSeconds(cfg.jwtRefreshTtlSecs()).toString();
        RefreshTokens.insert(UUID.randomUUID().toString(), userId, deviceId, refresh, expires);
        // Map.of 不接受 null：user 载荷用 LinkedHashMap 逐字段组装（email 可空，空串占位）
        var user = new java.util.LinkedHashMap<String, Object>();
        user.put("id", userId);
        user.put("username", username);
        user.put("email", email == null ? "" : email);
        user.put("displayName", display == null ? "" : display);
        user.put("role", role);
        ctx.json(200, Map.of(
            "user", user,
            "tokenPair", Map.of("accessToken", access, "refreshToken", refresh,
                    "expiresInSecs", cfg.jwtAccessTtlSecs(), "deviceId", deviceId)
        ));
    }
}

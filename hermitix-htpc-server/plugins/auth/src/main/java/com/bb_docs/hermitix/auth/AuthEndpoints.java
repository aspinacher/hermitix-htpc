package com.bb_docs.hermitix.auth;

import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import com.bb_docs.hermitix.server.api.http.HttpExchange;
import com.bb_docs.hermitix.server.api.http.Router;
import com.bb_docs.hermitix.server.api.security.Principal;
import com.fasterxml.jackson.core.type.TypeReference;
import com.fasterxml.jackson.databind.ObjectMapper;

import java.io.IOException;
import java.util.LinkedHashMap;
import java.util.Map;

/**
 * HTTP 端点（前缀 /api/auth，03 CP-1 API 清单）。
 * 只写 DTO/字节，信封由宿主统一叠加；业务异常统一抛 ApiException（宿主转错误信封）。
 */
final class AuthEndpoints {

    private static final ObjectMapper JSON = new ObjectMapper();

    private final AuthServiceImpl auth;

    private AuthEndpoints(AuthServiceImpl auth) {
        this.auth = auth;
    }

    static void register(Router router, AuthServiceImpl auth, com.bb_docs.hermitix.server.api.http.Middleware guard) {
        AuthEndpoints endpoints = new AuthEndpoints(auth);
        // 公开（无需 Bearer）：登录/刷新（body 带 refresh）/配对/remember。
        // Q2（00 §B.1「必须由 dad 授权，他人不可自建」）：register 挂 softGuard——
        // 无 Authorization 头=匿名放行（仅冷启动引导生效，users 空表才放行）；
        // 带头必须有效 Bearer（管理员授权新增成员）。授权判定在 register 内。
        router.post("/api/auth/register", auth.softGuard(), endpoints::handleRegister);
        router.post("/api/auth/login", endpoints::handleLogin);
        router.post("/api/auth/refresh", endpoints::handleRefresh);
        router.post("/api/auth/pair", endpoints::handlePairCreate);
        router.get("/api/auth/pair/{id}", endpoints::handlePairPoll);
        // bind 需携带调用方 Bearer（handler 内 requirePrincipal 取 principal.userId），必须挂 guard
        router.post("/api/auth/pair/{id}/bind", guard, endpoints::handlePairBind);
        router.post("/api/auth/login_remember", endpoints::handleLoginRemember);
        router.post("/api/auth/auto_login", endpoints::handleLoginRemember);
        // 受保护（guard 中间件校验 Bearer 并绑定 Principal）
        router.post("/api/auth/logout", guard, endpoints::handleLogout);
        router.post("/api/auth/password", guard, endpoints::handlePassword);
        router.get("/api/auth/me", guard, endpoints::handleMe);
        router.get("/api/auth/sessions", guard, endpoints::handleSessions);
        router.delete("/api/auth/sessions", guard, endpoints::handleRevokeAll);
        router.delete("/api/auth/sessions/{id}", guard, endpoints::handleRevokeSession);
        router.put("/api/auth/users/{id}/role", guard, endpoints::handleSetRole);
        router.put("/api/auth/users/{id}/disabled", guard, endpoints::handleSetDisabled);
        router.post("/api/auth/users/{id}/reset-password", guard, endpoints::handleResetPassword);
    }

    // ---------------------------------------------------------------- 认证（FP-C11）

    private void handleRegister(HttpExchange exchange) throws IOException {
        Map<String, Object> body = readJson(exchange);
        AuthServiceImpl.UserView view = auth.register(text(body.get("username")), text(body.get("password")),
                text(body.get("email")), clientIp(exchange));
        exchange.response().json(201, tokenPayload(null, AuthServiceImpl.AuthTokens.class, view));
    }

    private void handleLogin(HttpExchange exchange) throws IOException {
        Map<String, Object> body = readJson(exchange);
        String rememberToken = text(body.get("rememberToken"));
        String username = text(body.get("username"));
        String password = text(body.get("password"));
        AuthServiceImpl.AuthTokens tokens;
        if (username != null && password != null && !username.isBlank() && !password.isBlank()) {
            boolean remember = truthy(body.get("remember"));
            tokens = auth.login(username, password, text(body.get("device")), remember, clientIp(exchange));
        } else if (rememberToken != null && !rememberToken.isBlank()) {
            tokens = auth.autoLogin(rememberToken);
        } else {
            throw ApiException.validation("缺少 username/password 或 rememberToken");
        }
        AuthServiceImpl.UserView view = auth.profile(String.valueOf(tokens.userId()));
        exchange.response().json(200, tokenPayload(tokens, AuthServiceImpl.AuthTokens.class, view));
    }

    private void handleLoginRemember(HttpExchange exchange) throws IOException {
        Map<String, Object> body = readJson(exchange);
        String remember = text(body.get("remember"));
        if (remember == null || remember.isBlank()) {
            throw ApiException.validation("缺少 remember（selector:validator）");
        }
        AuthServiceImpl.AuthTokens tokens = auth.autoLogin(remember);
        AuthServiceImpl.UserView view = auth.profile(String.valueOf(tokens.userId()));
        exchange.response().json(200, tokenPayload(tokens, AuthServiceImpl.AuthTokens.class, view));
    }

    private void handleRefresh(HttpExchange exchange) throws IOException {
        Map<String, Object> body = readJson(exchange);
        String refresh = text(body.get("refresh"));
        String remember = text(body.get("remember"));
        AuthServiceImpl.AuthTokens tokens;
        if (refresh != null && !refresh.isBlank()) {
            tokens = auth.refresh(refresh);
        } else if (remember != null && !remember.isBlank()) {
            tokens = auth.autoLogin(remember);
        } else {
            throw ApiException.validation("缺少 refresh 或 remember 令牌");
        }
        AuthServiceImpl.UserView view = auth.profile(String.valueOf(tokens.userId()));
        exchange.response().json(200, tokenPayload(tokens, AuthServiceImpl.AuthTokens.class, view));
    }

    private void handleLogout(HttpExchange exchange) {
        Principal principal = requirePrincipal();
        String header = exchange.request().header("Authorization");
        auth.logout(bearer(header));
        exchange.response().json(200, Map.of("ok", true, "userId", principal.userId()));
    }

    private void handlePassword(HttpExchange exchange) throws IOException {
        Principal principal = requirePrincipal();
        Map<String, Object> body = readJson(exchange);
        auth.changePassword(principal.userId(), text(body.get("oldPassword")), text(body.get("newPassword")));
        exchange.response().json(200, Map.of("ok", true));
    }

    private void handleMe(HttpExchange exchange) {
        Principal principal = requirePrincipal();
        AuthServiceImpl.UserView view = auth.profile(principal.userId());
        exchange.response().json(200, tokenPayload(null, AuthServiceImpl.AuthTokens.class, view));
    }

    // ---------------------------------------------------------------- 会话/设备（FP-C14）

    private void handleSessions(HttpExchange exchange) {
        Principal principal = requirePrincipal();
        exchange.response().json(200, Map.of("sessions", auth.sessions(principal.userId())));
    }

    private void handleRevokeAll(HttpExchange exchange) {
        Principal principal = requirePrincipal();
        auth.revokeAllSessions(principal.userId());
        exchange.response().json(200, Map.of("ok", true));
    }

    private void handleRevokeSession(HttpExchange exchange) {
        Principal principal = requirePrincipal();
        String sessionId = exchange.request().pathVar("id");
        if (!auth.revokeSession(principal.userId(), sessionId)) {
            throw ApiException.notFound("会话不存在: " + sessionId);
        }
        exchange.response().json(200, Map.of("ok", true));
    }

    // ---------------------------------------------------------------- RBAC 管理（FP-C15/C16）

    private void handleSetRole(HttpExchange exchange) throws IOException {
        auth.requirePermission("auth:user:manage");
        String userId = exchange.request().pathVar("id");
        Map<String, Object> body = readJson(exchange);
        auth.setRole(userId, text(body.get("role")));
        exchange.response().json(200, Map.of("ok", true));
    }

    private void handleSetDisabled(HttpExchange exchange) throws IOException {
        auth.requirePermission("auth:user:manage");
        String userId = exchange.request().pathVar("id");
        Map<String, Object> body = readJson(exchange);
        Object disabled = body.get("disabled");
        boolean flag = disabled instanceof Boolean flagValue ? flagValue
                : Boolean.parseBoolean(String.valueOf(disabled));
        auth.setDisabled(userId, flag);
        exchange.response().json(200, Map.of("ok", true));
    }

    private void handleResetPassword(HttpExchange exchange) throws IOException {
        auth.requirePermission("auth:user:manage");
        String userId = exchange.request().pathVar("id");
        Map<String, Object> body = readJson(exchange);
        auth.resetPassword(userId, text(body.get("newPassword")));
        exchange.response().json(200, Map.of("ok", true));
    }

    // ---------------------------------------------------------------- 扫码配对（FP-C12）

    private void handlePairCreate(HttpExchange exchange) {
        AuthServiceImpl.PairCreated created = auth.createPair(clientIp(exchange));
        Map<String, Object> payload = new LinkedHashMap<>();
        payload.put("pair_id", created.pairId());
        payload.put("qr_code_data", created.qrData());
        payload.put("expires_in", created.expiresIn());
        exchange.response().json(200, payload);
    }

    private void handlePairPoll(HttpExchange exchange) {
        AuthServiceImpl.PairStatus status = auth.pollPair(exchange.request().pathVar("id"));
        Map<String, Object> payload = new LinkedHashMap<>();
        payload.put("status", status.status());
        if ("bound".equals(status.status())) {
            payload.put("access", status.access());
            payload.put("refresh", status.refresh());
            payload.put("expires_in", status.expiresIn());
            payload.put("token_type", "Bearer");
        }
        exchange.response().json(200, payload);
    }

    private void handlePairBind(HttpExchange exchange) {
        Principal principal = requirePrincipal();
        AuthServiceImpl.AuthTokens tokens = auth.bindPair(exchange.request().pathVar("id"), principal.userId());
        AuthServiceImpl.UserView view = auth.profile(principal.userId());
        exchange.response().json(200, tokenPayload(tokens, AuthServiceImpl.AuthTokens.class, view));
    }

    // ---------------------------------------------------------------- 内部

    private Principal requirePrincipal() {
        Principal principal = auth.current();
        if (principal == null) {
            throw ApiException.unauthorized("当前请求未认证");
        }
        return principal;
    }

    private static String bearer(String header) {
        String prefix = "Bearer ";
        if (header == null || !header.startsWith(prefix)) {
            throw ApiException.unauthorized("Authorization 头须为 Bearer 方案");
        }
        return header.substring(prefix.length()).trim();
    }

    private static String clientIp(HttpExchange exchange) {
        String forwarded = exchange.request().header("X-Forwarded-For");
        if (forwarded != null && !forwarded.isBlank()) {
            int comma = forwarded.indexOf(',');
            return comma > 0 ? forwarded.substring(0, comma).trim() : forwarded.trim();
        }
        return "unknown";
    }

    private static Map<String, Object> readJson(HttpExchange exchange) throws IOException {
        byte[] body = exchange.request().body();
        if (body == null || body.length == 0) {
            return Map.of();
        }
        try {
            return JSON.readValue(body, new TypeReference<Map<String, Object>>() {
            });
        } catch (com.fasterxml.jackson.core.JsonProcessingException e) {
            // 自审：畸形 JSON → 400 BAD_REQUEST（此前 500 INTERNAL——语义纠正）
            throw new ApiException(ErrorCode.BAD_REQUEST, "请求体 JSON 格式错误");
        }
    }

    private static String text(Object value) {
        return value == null ? null : String.valueOf(value);
    }

    private static boolean truthy(Object value) {
        if (value instanceof Boolean flag) {
            return flag;
        }
        String raw = text(value);
        if (raw == null) {
            return false;
        }
        String normalized = raw.trim().toLowerCase(java.util.Locale.ROOT);
        return "true".equals(normalized) || "yes".equals(normalized) || "on".equals(normalized)
                || "1".equals(normalized);
    }

    private static Map<String, Object> tokenPayload(AuthServiceImpl.AuthTokens tokens,
            Class<AuthServiceImpl.AuthTokens> ignored, AuthServiceImpl.UserView view) {
        Map<String, Object> payload = new LinkedHashMap<>();
        if (tokens != null) {
            payload.put("access", tokens.access());
            payload.put("refresh", tokens.refresh());
            payload.put("expires_in", tokens.expiresIn());
            payload.put("token_type", "Bearer");
            if (tokens.remember() != null) {
                payload.put("remember", tokens.remember());
            }
        }
        if (view != null) {
            Map<String, Object> user = new LinkedHashMap<>();
            user.put("userId", view.userId());
            user.put("username", view.username());
            user.put("email", view.email());
            user.put("status", view.status());
            user.put("roles", view.roles());
            payload.put("user", user);
        }
        return payload;
    }
}

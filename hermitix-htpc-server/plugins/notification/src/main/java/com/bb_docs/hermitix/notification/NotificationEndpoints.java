package com.bb_docs.hermitix.notification;

import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.HttpExchange;
import com.bb_docs.hermitix.server.api.http.Middleware;
import com.bb_docs.hermitix.server.api.http.Router;
import com.bb_docs.hermitix.server.api.security.Principal;
import com.bb_docs.hermitix.server.api.spi.AuthService;

import java.util.LinkedHashMap;
import java.util.Map;

/**
 * 通知中心 API（设计 §4 六端点）。
 *
 * <p>鉴权口径：全部仅 guard（任意认证用户，只回本人）——通知是用户端个人资源，
 * 不加 requirePermission（§5.1 理由之一；管理端全局视图非本期，将来种子 notification:read-admin 授 admin）。
 * 错误码：401（guard）/404（不存在或非本人，不可见=不存在口径，VisionTrashService:140 同款）/
 * 400（未确认清空，FM purge 确认门 FmService:585-587 同款）/422（参数越界）。
 * 响应一律经 response.json 交宿主叠加信封 {code,message,data,traceId}——数据在 data 下（fe-fm 批实证）。 */
final class NotificationEndpoints {

    /** 测试注入键：?token= 类旁路或测试路由表直接预置 Principal（vision/media 同款模式）。 */
    static final String PRINCIPAL_ATTR = "notification.principal";

    private static final int DEFAULT_SIZE = 20;
    private static final int MAX_SIZE = 200;

    private NotificationEndpoints() {
    }

    static void register(Router router, NotificationStore store, AuthService auth) {
        Middleware guard = auth.guard();
        router.get("/api/notifications", guard, e -> list(e, store, auth));
        router.get("/api/notifications/unread-count", guard, e -> unreadCount(e, store, auth));
        router.post("/api/notifications/{id}/read", guard, e -> markRead(e, store, auth));
        router.post("/api/notifications/read-all", guard, e -> markAllRead(e, store, auth));
        router.delete("/api/notifications/{id}", guard, e -> deleteOne(e, store, auth));
        router.delete("/api/notifications", guard, e -> deleteAll(e, store, auth));
    }

    /** GET /api/notifications?unreadOnly&page&size — 列表+未读计数+分页（size 钳制照 AuditEndpoints:38）。 */
    private static void list(HttpExchange e, NotificationStore store, AuthService auth) {
        String userId = userIdOf(e, auth);
        Map<String, String> q = e.request().queryParams();
        boolean unreadOnly = "true".equalsIgnoreCase(q.get("unreadOnly"));
        long page = parseLong(q.get("page"), 1L);
        int size = (int) parseLong(q.get("size"), DEFAULT_SIZE);
        int limit = Math.min(Math.max(size, 1), MAX_SIZE);
        e.response().json(200, store.list(userId, unreadOnly, Math.max(page, 1), limit));
    }

    /** GET /api/notifications/unread-count — 徽标轮询轻量端点（首版 30s 轮询，设计 §6.2）。 */
    private static void unreadCount(HttpExchange e, NotificationStore store, AuthService auth) {
        String userId = userIdOf(e, auth);
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("unreadCount", store.unreadCount(userId));
        e.response().json(200, out);
    }

    /** POST /api/notifications/{id}/read — 已读（幂等：已读再读仍 ok；非本人/不存在 404）。 */
    private static void markRead(HttpExchange e, NotificationStore store, AuthService auth) {
        String userId = userIdOf(e, auth);
        long id = idOf(e);
        if (!store.markRead(userId, id)) {
            throw ApiException.notFound("通知不存在: " + id);
        }
        e.response().json(200, Map.of("ok", true));
    }

    /** POST /api/notifications/read-all — 全部已读；updatedCount=本次实际更新数（仅未读行）。 */
    private static void markAllRead(HttpExchange e, NotificationStore store, AuthService auth) {
        String userId = userIdOf(e, auth);
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("ok", true);
        out.put("updatedCount", store.markAllRead(userId));
        e.response().json(200, out);
    }

    /** DELETE /api/notifications/{id} — 删除单条（非本人/不存在 404）。 */
    private static void deleteOne(HttpExchange e, NotificationStore store, AuthService auth) {
        String userId = userIdOf(e, auth);
        long id = idOf(e);
        if (!store.delete(userId, id)) {
            throw ApiException.notFound("通知不存在: " + id);
        }
        e.response().json(200, Map.of("ok", true));
    }

    /** DELETE /api/notifications?confirmed=true — 清空；确认门同 fm purge（FmService:585-587），未确认 400。 */
    private static void deleteAll(HttpExchange e, NotificationStore store, AuthService auth) {
        String userId = userIdOf(e, auth);
        String confirmed = e.request().queryParams().get("confirmed");
        if (!"true".equalsIgnoreCase(confirmed)) {
            throw ApiException.badRequest("清空通知需显式确认（confirmed=true）");
        }
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("ok", true);
        out.put("deletedCount", store.deleteAll(userId));
        e.response().json(200, out);
    }

    // ---------------------------------------------------------------- 工具

    /** 当前用户：测试预置 attr 优先（测试路由表不执行中间件），回落 guard 的 ScopedValue 绑定；无则 401。 */
    static String userIdOf(HttpExchange e, AuthService auth) {
        Principal principal = e.attr(PRINCIPAL_ATTR, Principal.class);
        if (principal == null && auth != null) {
            principal = auth.current();
        }
        if (principal == null) {
            throw ApiException.unauthorized("当前请求未认证");
        }
        return principal.userId();
    }

    private static long idOf(HttpExchange e) {
        String raw = e.request().pathVar("id");
        if (raw == null || raw.isBlank()) {
            throw ApiException.validation("缺少通知 id");
        }
        try {
            return Long.parseLong(raw.trim());
        } catch (NumberFormatException failure) {
            throw ApiException.validation("通知 id 非法: " + raw);
        }
    }

    private static long parseLong(String raw, long def) {
        if (raw == null || raw.isBlank()) {
            return def;
        }
        try {
            return Long.parseLong(raw.trim());
        } catch (NumberFormatException failure) {
            return def;
        }
    }
}

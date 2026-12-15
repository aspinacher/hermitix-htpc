package com.bb_docs.hermitix.notification;

import com.bb_docs.hermitix.notification.mapper.NotificationMapper;
import com.bb_docs.hermitix.server.api.event.ServerEvent;
import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import com.bb_docs.hermitix.server.api.http.HttpExchange;
import com.bb_docs.hermitix.server.api.security.Principal;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import java.time.Instant;
import java.util.List;
import java.util.Map;
import java.util.Set;

import static org.junit.jupiter.api.Assertions.*;

/**
 * 通知中心 API 端点测试（设计 §7 B2 口径）：未登录 401/跨用户 404/未确认 400/已读幂等/size 钳制。
 *
 * <p>信封口径：端点把 data 交 response.json，宿主叠加 {code,message,data,traceId}（HttpResponseImpl）——
 * 测试断 data 层形状；信封注入本身由宿主 EnvelopeTest 覆盖（fe-fm 批教训：前端读 body.data）。
 * 测试路由表执行路由级中间件（NotificationTestRouter）——guard 挂载与 401 口径实测。
 */
class NotificationEndpointsTest {

    private static final Instant AT = Instant.parse("2026-12-16T04:00:00Z");

    private NotificationH2DataAccess data;
    private NotificationStore store;
    private NotificationTestRouter router;

    @BeforeEach
    void setUp() {
        data = NotificationH2DataAccess.start();
        data.migrate(List.of(NotificationH2DataAccess.MIGRATION_LOCATION), NotificationH2DataAccess.HISTORY_TABLE);
        data.registerMappers(List.of(NotificationMapper.class));
        data.assertMappersRegistered(List.of(NotificationMapper.class));
        store = new NotificationStore(data, NotificationConfig.empty());
        router = new NotificationTestRouter();
        NotificationEndpoints.register(router, store, new NotificationTestAuthService());
    }

    // ---------- 路由注册完整性（设计 §4 六端点） ----------

    @Test
    @DisplayName("六端点全部注册（方法+路径与设计 §4 一致）")
    void allSixRoutesRegistered() {
        assertNotNull(router.route("GET", "/api/notifications"));
        assertNotNull(router.route("GET", "/api/notifications/unread-count"));
        assertNotNull(router.route("POST", "/api/notifications/{id}/read"));
        assertNotNull(router.route("POST", "/api/notifications/read-all"));
        assertNotNull(router.route("DELETE", "/api/notifications/{id}"));
        assertNotNull(router.route("DELETE", "/api/notifications"));
    }

    // ---------- 401 ----------

    @Test
    @DisplayName("未登录 401：无 Principal attr → guard 短路（六端点同口径）")
    void unauthenticatedGets401() throws Exception {
        ApiException listError = assertThrows(ApiException.class,
                () -> invoke("GET", "/api/notifications", null, Map.of(), null));
        assertEquals(ErrorCode.UNAUTHORIZED, listError.code());
        assertEquals(401, listError.httpStatus());
        assertThrows(ApiException.class, () -> invoke("GET", "/api/notifications/unread-count", null, Map.of(), null));
        assertThrows(ApiException.class, () -> invoke("POST", "/api/notifications/{id}/read", null, Map.of("id", "1"), null));
        assertThrows(ApiException.class, () -> invoke("POST", "/api/notifications/read-all", null, Map.of(), null));
        assertThrows(ApiException.class, () -> invoke("DELETE", "/api/notifications/{id}", null, Map.of("id", "1"), null));
        assertThrows(ApiException.class, () -> invoke("DELETE", "/api/notifications", null, Map.of(), null));
    }

    // ---------- 列表/未读计数 ----------

    @Test
    @SuppressWarnings("unchecked")
    void listAndUnreadCount() throws Exception {
        seed("u1", 3);
        HttpExchange listExchange = invoke("GET", "/api/notifications", "page=1&size=2", Map.of(), "u1");
        Map<String, Object> body = (Map<String, Object>) bodyOf(listExchange);
        assertEquals(200, statusOf(listExchange));
        assertEquals(1L, ((Number) body.get("page")).longValue());
        assertEquals(2, ((Number) body.get("size")).intValue());
        assertEquals(3L, ((Number) body.get("total")).longValue());
        assertEquals(3L, ((Number) body.get("unreadCount")).longValue());
        assertEquals(2, ((List<Object>) body.get("items")).size());

        HttpExchange countExchange = invoke("GET", "/api/notifications/unread-count", null, Map.of(), "u1");
        Map<String, Object> countBody = (Map<String, Object>) bodyOf(countExchange);
        assertEquals(3L, ((Number) countBody.get("unreadCount")).longValue(), "徽标轮询轻量端点");

        // 已读一条 → 未读计数联动
        long firstId = ((Number) ((List<Map<String, Object>>) body.get("items")).get(0).get("id")).longValue();
        invoke("POST", "/api/notifications/{id}/read", null, Map.of("id", String.valueOf(firstId)), "u1");
        countBody = (Map<String, Object>) bodyOf(invoke("GET", "/api/notifications/unread-count", null, Map.of(), "u1"));
        assertEquals(2L, ((Number) countBody.get("unreadCount")).longValue());
    }

    @Test
    @SuppressWarnings("unchecked")
    void sizeClampAndUnreadOnly() throws Exception {
        seed("u1", 4);
        // size 钳制照 AuditEndpoints:38：[1, 200]
        Map<String, Object> oversized = (Map<String, Object>) bodyOf(invoke("GET", "/api/notifications", "size=500", Map.of(), "u1"));
        assertEquals(200, ((Number) oversized.get("size")).intValue(), "size 上限钳制 200");
        Map<String, Object> undersized = (Map<String, Object>) bodyOf(invoke("GET", "/api/notifications", "size=0", Map.of(), "u1"));
        assertEquals(1, ((Number) undersized.get("size")).intValue(), "size 下限钳制 1");
        Map<String, Object> badPage = (Map<String, Object>) bodyOf(invoke("GET", "/api/notifications", "page=-3", Map.of(), "u1"));
        assertEquals(1L, ((Number) badPage.get("page")).longValue(), "page<1 回落 1");

        long firstId = ((Number) ((List<Map<String, Object>>) oversized.get("items")).get(0).get("id")).longValue();
        invoke("POST", "/api/notifications/{id}/read", null, Map.of("id", String.valueOf(firstId)), "u1");
        Map<String, Object> unreadOnly = (Map<String, Object>) bodyOf(
                invoke("GET", "/api/notifications", "unreadOnly=true", Map.of(), "u1"));
        assertEquals(3, ((List<Object>) unreadOnly.get("items")).size(), "unreadOnly 过滤已读");
        assertEquals(4L, ((Number) unreadOnly.get("total")).longValue());
    }

    // ---------- 已读幂等 / 跨用户 404 ----------

    @Test
    void markReadIdempotentAndScoped() throws Exception {
        seed("u1", 2);
        seed("u2", 1);
        long u1Id = firstIdOf("u1");
        long u2Id = firstIdOf("u2");

        Map<String, Object> first = (Map<String, Object>) bodyOf(
                invoke("POST", "/api/notifications/{id}/read", null, Map.of("id", String.valueOf(u1Id)), "u1"));
        assertEquals(Boolean.TRUE, first.get("ok"));
        Map<String, Object> second = (Map<String, Object>) bodyOf(
                invoke("POST", "/api/notifications/{id}/read", null, Map.of("id", String.valueOf(u1Id)), "u1"));
        assertEquals(Boolean.TRUE, second.get("ok"), "已读幂等：重复已读仍 ok");

        // 跨用户：u2 读 u1 的行 → 404（不可见=不存在，不泄露归属）
        ApiException foreign = assertThrows(ApiException.class, () ->
                invoke("POST", "/api/notifications/{id}/read", null, Map.of("id", String.valueOf(u1Id)), "u2"));
        assertEquals(ErrorCode.NOT_FOUND, foreign.code());
        // 不存在的 id → 404
        ApiException missing = assertThrows(ApiException.class, () ->
                invoke("POST", "/api/notifications/{id}/read", null, Map.of("id", "999999"), "u1"));
        assertEquals(ErrorCode.NOT_FOUND, missing.code());
        // 非数字 id → 422（参数越界）
        ApiException malformed = assertThrows(ApiException.class, () ->
                invoke("POST", "/api/notifications/{id}/read", null, Map.of("id", "abc"), "u1"));
        assertEquals(ErrorCode.VALIDATION, malformed.code());
        assertEquals(422, malformed.httpStatus());
        assertNotNull(u2Id);
    }

    @Test
    void markAllRead() throws Exception {
        seed("u1", 3);
        Map<String, Object> body = (Map<String, Object>) bodyOf(
                invoke("POST", "/api/notifications/read-all", null, Map.of(), "u1"));
        assertEquals(Boolean.TRUE, body.get("ok"));
        assertEquals(3, ((Number) body.get("updatedCount")).intValue());
        Map<String, Object> count = (Map<String, Object>) bodyOf(
                invoke("GET", "/api/notifications/unread-count", null, Map.of(), "u1"));
        assertEquals(0L, ((Number) count.get("unreadCount")).longValue());
    }

    // ---------- 删除 ----------

    @Test
    void deleteOneScoped() throws Exception {
        seed("u1", 2);
        seed("u2", 1);
        long u1Id = firstIdOf("u1");
        ApiException foreign = assertThrows(ApiException.class, () ->
                invoke("DELETE", "/api/notifications/{id}", null, Map.of("id", String.valueOf(u1Id)), "u2"));
        assertEquals(ErrorCode.NOT_FOUND, foreign.code(), "跨用户删除=不存在");
        Map<String, Object> body = (Map<String, Object>) bodyOf(
                invoke("DELETE", "/api/notifications/{id}", null, Map.of("id", String.valueOf(u1Id)), "u1"));
        assertEquals(Boolean.TRUE, body.get("ok"));
        assertEquals(1L, ((Number) ((Map<String, Object>) bodyOf(
                invoke("GET", "/api/notifications", null, Map.of(), "u1"))).get("total")).longValue(),
                "本人剩 1 条");
    }

    @Test
    void deleteAllRequiresConfirmation() throws Exception {
        seed("u1", 3);
        // 未确认 → 400（确认门同 fm purge FmService:585-587）
        ApiException unconfirmed = assertThrows(ApiException.class, () ->
                invoke("DELETE", "/api/notifications", null, Map.of(), "u1"));
        assertEquals(ErrorCode.BAD_REQUEST, unconfirmed.code());
        assertEquals(400, unconfirmed.httpStatus());
        assertEquals(3L, ((Number) ((Map<String, Object>) bodyOf(
                invoke("GET", "/api/notifications", null, Map.of(), "u1"))).get("total")).longValue(),
                "未确认不动数据");
        // confirmed=true → 清空
        Map<String, Object> body = (Map<String, Object>) bodyOf(
                invoke("DELETE", "/api/notifications", "confirmed=true", Map.of(), "u1"));
        assertEquals(Boolean.TRUE, body.get("ok"));
        assertEquals(3, ((Number) body.get("deletedCount")).intValue());
        assertEquals(0L, ((Number) ((Map<String, Object>) bodyOf(
                invoke("GET", "/api/notifications", null, Map.of(), "u1"))).get("total")).longValue());
    }

    // ---------- 用户隔离（端点级） ----------

    @Test
    @SuppressWarnings("unchecked")
    void endpointUserIsolation() throws Exception {
        seed("u1", 2);
        seed("u2", 1);
        Map<String, Object> u1List = (Map<String, Object>) bodyOf(invoke("GET", "/api/notifications", null, Map.of(), "u1"));
        Map<String, Object> u2List = (Map<String, Object>) bodyOf(invoke("GET", "/api/notifications", null, Map.of(), "u2"));
        assertEquals(2L, ((Number) u1List.get("total")).longValue());
        assertEquals(1L, ((Number) u2List.get("total")).longValue(), "只回本人");
        assertEquals(2L, ((Number) ((Map<String, Object>) bodyOf(
                invoke("DELETE", "/api/notifications", "confirmed=true", Map.of(), "u1"))).get("deletedCount")).longValue(),
                "清空只清本人");
        assertEquals(1L, ((Number) ((Map<String, Object>) bodyOf(
                invoke("GET", "/api/notifications", null, Map.of(), "u2"))).get("total")).longValue(), "他人不受影响");
    }

    // ---------- 夹具 ----------

    /** 以 UserLoggedIn 事件灌 n 条通知（info、无聚合键，一行一条）。 */
    private void seed(String userId, int n) {
        for (int i = 0; i < n; i++) {
            store.deliver(NotificationMapping.from(
                    new ServerEvent.UserLoggedIn(userId, "dev-" + userId + "-" + i, AT.plusSeconds(i))));
        }
    }

    private long firstIdOf(String userId) {
        try {
            Map<String, Object> body = (Map<String, Object>) bodyOf(invoke("GET", "/api/notifications", null, Map.of(), userId));
            List<Map<String, Object>> items = (List<Map<String, Object>>) body.get("items");
            assertFalse(items.isEmpty(), "夹具应已灌入: " + userId);
            return ((Number) items.get(0).get("id")).longValue();
        } catch (Exception failure) {
            throw new IllegalStateException(failure);
        }
    }

    private HttpExchange invoke(String method, String template, String query, Map<String, String> pathVars, String userId) throws Exception {
        NotificationTestRouter.Route route = router.route(method, template);
        assertNotNull(route, "路由必须注册: " + method + " " + template);
        NotificationTestExchange exchange = new NotificationTestExchange(method, template, query, pathVars);
        if (userId != null) {
            exchange.attr(NotificationEndpoints.PRINCIPAL_ATTR,
                    new Principal(userId, userId, Set.of(), Set.of(), "test-device"));
        }
        router.invoke(route, exchange);
        return exchange;
    }

    private static Object bodyOf(HttpExchange exchange) {
        return ((NotificationTestExchange.CapturedResponse) exchange.response()).body();
    }

    private static int statusOf(HttpExchange exchange) {
        return ((NotificationTestExchange.CapturedResponse) exchange.response()).status();
    }
}
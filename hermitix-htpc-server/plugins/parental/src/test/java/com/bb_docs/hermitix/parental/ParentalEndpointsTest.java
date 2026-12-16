package com.bb_docs.hermitix.parental;

import com.bb_docs.hermitix.parental.mapper.FamilyChildMapper;
import com.bb_docs.hermitix.parental.mapper.ParentalMappers;
import com.bb_docs.hermitix.parental.model.FamilyChild;
import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import com.bb_docs.hermitix.server.api.http.HttpExchange;
import com.bb_docs.hermitix.server.api.security.Principal;
import com.fasterxml.jackson.databind.ObjectMapper;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import java.time.LocalDateTime;
import java.util.List;
import java.util.Map;
import java.util.Set;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * COM-12 · B2 治理端点测试（分册1 §3.2/§3.3）：路由注册完整性/未登录 401/权限 403/G16 404 不泄露/
 * 策略 CRUD+rev/PIN 设校验+限流（3 次/5 次）/policy/me Q9 回落+守护人代理/pin/verify grant/422 闭集校验。
 * 信封口径：端点把 data 交 response.json，宿主叠加信封——测试断 data 层形状（notification 同款）。
 * 测试路由表执行路由级中间件（ParentalTestRouter）——guard 与 requirePermission 口径实测。
 */
class ParentalEndpointsTest {

    private static final ObjectMapper JSON = new ObjectMapper();

    private ParentalH2DataAccess data;
    private ParentalStore store;
    private ParentalTestRouter router;

    @BeforeEach
    void setUp() {
        data = ParentalH2DataAccess.start();
        data.ensureAuthPermissionTables();
        data.migrate(List.of(ParentalH2DataAccess.MIGRATION_LOCATION), ParentalH2DataAccess.HISTORY_TABLE);
        data.registerMappers(ParentalMappers.all());
        data.assertMappersRegistered(ParentalMappers.all());
        store = new ParentalStore(data, ParentalConfig.empty());
        router = new ParentalTestRouter();
        ParentalEndpoints.register(router, store, new ParentalTestAuthService());
    }

    @AfterEach
    void tearDown() {
        if (data != null) {
            data.close();
        }
    }

    // ---------- 路由注册完整性（B2 七端点） ----------

    @Test
    @DisplayName("七端点全部注册（方法+路径与设计 §3.2/§3.3 一致）")
    void allRoutesRegistered() {
        assertNotNull(router.route("GET", "/api/parental/policies"));
        assertNotNull(router.route("GET", "/api/parental/policies/{childUserId}"));
        assertNotNull(router.route("PUT", "/api/parental/policies/{childUserId}"));
        assertNotNull(router.route("DELETE", "/api/parental/policies/{childUserId}"));
        assertNotNull(router.route("PUT", "/api/parental/policies/{childUserId}/pin"));
        assertNotNull(router.route("GET", "/api/parental/policy/me"));
        assertNotNull(router.route("POST", "/api/parental/pin/verify"));
    }

    // ---------- 401（guard 实测） ----------

    @Test
    @DisplayName("未登录 401：无 Principal attr → guard 短路（七端点同口径）")
    void unauthenticatedGets401() throws Exception {
        ApiException listError = assertThrows(ApiException.class,
                () -> invoke("GET", "/api/parental/policies", null, Map.of(), null, null));
        assertEquals(ErrorCode.UNAUTHORIZED, listError.code());
        assertEquals(401, listError.httpStatus());
        assertThrows(ApiException.class, () -> invoke("GET", "/api/parental/policies/{childUserId}", null, Map.of("childUserId", "kid1"), null, null));
        assertThrows(ApiException.class, () -> invoke("PUT", "/api/parental/policies/{childUserId}", null, Map.of("childUserId", "kid1"), null, "{}"));
        assertThrows(ApiException.class, () -> invoke("DELETE", "/api/parental/policies/{childUserId}", null, Map.of("childUserId", "kid1"), null, null));
        assertThrows(ApiException.class, () -> invoke("PUT", "/api/parental/policies/{childUserId}/pin", null, Map.of("childUserId", "kid1"), null, "{}"));
        assertThrows(ApiException.class, () -> invoke("GET", "/api/parental/policy/me", null, Map.of(), null, null));
        assertThrows(ApiException.class, () -> invoke("POST", "/api/parental/pin/verify", null, Map.of(), null, "{}"));
    }
    // ---------- 权限（治理面=guard+parental:policy:manage；客户端面=仅 guard） ----------

    @Test
    @DisplayName("权限 403：无权限点用户调治理面五端点=403（audit 范式）；客户端面不受权限点限制")
    void governanceRequiresPermission() throws Exception {
        Principal kid = plain("kid1");
        // 治理面：guard 通过但缺 parental:policy:manage → 403（显式语义，G16 针对资源存在性不冲突）
        ApiException listError = assertThrows(ApiException.class,
                () -> invoke("GET", "/api/parental/policies", null, Map.of(), kid, null));
        assertEquals(ErrorCode.FORBIDDEN, listError.code());
        assertEquals(403, listError.httpStatus());
        assertThrows(ApiException.class, () -> invoke("GET", "/api/parental/policies/{childUserId}", null, Map.of("childUserId", "kid1"), kid, null));
        assertThrows(ApiException.class, () -> invoke("PUT", "/api/parental/policies/{childUserId}", null, Map.of("childUserId", "kid1"), kid, "{}"));
        assertThrows(ApiException.class, () -> invoke("DELETE", "/api/parental/policies/{childUserId}", null, Map.of("childUserId", "kid1"), kid, null));
        assertThrows(ApiException.class, () -> invoke("PUT", "/api/parental/policies/{childUserId}/pin", null, Map.of("childUserId", "kid1"), kid, "{}"));

        // 客户端面：guard only——policy/me 可达（无策略行回落 Q9 默认）；pin/verify 无策略行=404
        HttpExchange me = invoke("GET", "/api/parental/policy/me", null, Map.of(), kid, null);
        assertEquals(200, statusOf(me));
        Map<String, Object> meBody = asMap(bodyOf(me));
        assertEquals(Boolean.FALSE, meBody.get("enabled"), "无策略行回落 Q9 默认：总开关关");
        ApiException verifyError = assertThrows(ApiException.class,
                () -> invoke("POST", "/api/parental/pin/verify", null, Map.of(), kid, "{\"pin\":\"1234\"}"));
        assertEquals(ErrorCode.NOT_FOUND, verifyError.code(), "pin/verify 无策略行=404");
    }

    // ---------- 治理面：admin 策略 CRUD ----------

    @Test
    @DisplayName("admin 策略 CRUD：PUT 新建 rev=0/更新 rev+1、GET 单条/列表、DELETE 幂等、审计留痕")
    void adminPolicyCrud() throws Exception {
        Principal admin = admin("dad");
        // PUT 新建（缺省字段=Q9 默认：enabled=false/60/30）
        HttpExchange created = invoke("PUT", "/api/parental/policies/{childUserId}", null,
                Map.of("childUserId", "kid1"), admin, "{\"dailyLimitMinutes\":45}");
        assertEquals(200, statusOf(created));
        Map<String, Object> createdBody = asMap(bodyOf(created));
        assertEquals(0, ((Number) createdBody.get("rev")).intValue(), "新建 rev=0");
        Map<String, Object> policy = asMap(createdBody.get("policy"));
        assertEquals("kid1", policy.get("childUserId"));
        assertEquals(Boolean.FALSE, policy.get("enabled"));
        assertEquals(45, ((Number) policy.get("dailyLimitMinutes")).intValue());
        assertEquals(30, ((Number) policy.get("extensionMinutes")).intValue());
        assertEquals(Boolean.FALSE, policy.get("pinSet"));

        // PUT 更新（enabled=true + 时段窗 + 域 + 分级）→ rev+1
        String updateBody = "{\"enabled\":true,\"dailyLimitMinutes\":90,\"windows\":[{\"days\":[6,7],\"startMin\":600,\"endMin\":1260}],\"allowedDomains\":[\"media\",\"learn\"],\"maxAgeRating\":2}";
        HttpExchange updated = invoke("PUT", "/api/parental/policies/{childUserId}", null,
                Map.of("childUserId", "kid1"), admin, updateBody);
        Map<String, Object> updatedBody = asMap(bodyOf(updated));
        assertEquals(1, ((Number) updatedBody.get("rev")).intValue(), "更新 rev+1");
        Map<String, Object> updatedPolicy = asMap(updatedBody.get("policy"));
        assertEquals(Boolean.TRUE, updatedPolicy.get("enabled"));
        assertEquals(2, ((Number) updatedPolicy.get("maxAgeRating")).intValue());
        assertEquals(List.of("media", "learn"), updatedPolicy.get("allowedDomains"));

        // GET 单条
        HttpExchange single = invoke("GET", "/api/parental/policies/{childUserId}", null, Map.of("childUserId", "kid1"), admin, null);
        Map<String, Object> singleBody = asMap(bodyOf(single));
        assertEquals("kid1", singleBody.get("childUserId"));
        assertEquals(1, ((Number) singleBody.get("rev")).intValue());

        // GET 列表（admin 全量）
        invoke("PUT", "/api/parental/policies/{childUserId}", null, Map.of("childUserId", "kid2"), admin, "{\"enabled\":true}");
        HttpExchange list = invoke("GET", "/api/parental/policies", null, Map.of(), admin, null);
        Map<String, Object> listBody = asMap(bodyOf(list));
        assertEquals(2, ((List<?>) listBody.get("policies")).size());

        // DELETE 幂等：删后 GET=404，再删仍 ok
        HttpExchange deleted = invoke("DELETE", "/api/parental/policies/{childUserId}", null, Map.of("childUserId", "kid1"), admin, null);
        assertEquals(Boolean.TRUE, asMap(bodyOf(deleted)).get("ok"));
        ApiException afterDelete = assertThrows(ApiException.class,
                () -> invoke("GET", "/api/parental/policies/{childUserId}", null, Map.of("childUserId", "kid1"), admin, null));
        assertEquals(ErrorCode.NOT_FOUND, afterDelete.code());
        HttpExchange deletedAgain = invoke("DELETE", "/api/parental/policies/{childUserId}", null, Map.of("childUserId", "kid1"), admin, null);
        assertEquals(Boolean.TRUE, asMap(bodyOf(deletedAgain)).get("ok"), "DELETE 幂等");

        // 审计留痕：policy_update ×3（kid1 两次+kid2 一次）+ policy_delete ×2（DELETE 两次调用各留痕）
        assertEquals(2, store.listAudit("kid1", 0, 10).stream().filter(e -> "policy_update".equals(e.getAction())).count());
        // policy_delete 留痕 ×2（DELETE 两次调用各一行：existed=true/false——审计对每次治理动作留痕）
        assertEquals(2, store.listAudit("kid1", 0, 10).stream().filter(e -> "policy_delete".equals(e.getAction())).count());
        assertEquals(1, store.listAudit("kid2", 0, 10).stream().filter(e -> "policy_update".equals(e.getAction())).count());
    }
    // ---------- G16：守护人管理范围（family_child active） ----------

    @Test
    @DisplayName("G16：守护人只见/只管自己儿童（family_child active）；非管理范围=404 不泄露")
    void guardianScopeIsolation() throws Exception {
        link("dad", "kid1");
        link("mom", "kid2");
        Principal dad = guardianWithPermission("dad");
        Principal mom = guardianWithPermission("mom");
        // store 层先落两条策略（admin 路径）
        store.putPolicy("kid1", new ParentalStore.PolicyDraft(true, 60, 30, null, null, null), "dad", LocalDateTime.now());
        store.putPolicy("kid2", new ParentalStore.PolicyDraft(true, 60, 30, null, null, null), "dad", LocalDateTime.now());

        // 列表：dad 只回 kid1；mom 只回 kid2
        HttpExchange dadList = invoke("GET", "/api/parental/policies", null, Map.of(), dad, null);
        List<?> dadPolicies = (List<?>) asMap(bodyOf(dadList)).get("policies");
        assertEquals(1, dadPolicies.size());
        assertEquals("kid1", asMap(dadPolicies.get(0)).get("childUserId"));
        HttpExchange momList = invoke("GET", "/api/parental/policies", null, Map.of(), mom, null);
        assertEquals("kid2", asMap(((List<?>) asMap(bodyOf(momList)).get("policies")).get(0)).get("childUserId"));

        // 单条：dad GET kid2 → 404（等价不存在，不泄露）
        ApiException foreignGet = assertThrows(ApiException.class,
                () -> invoke("GET", "/api/parental/policies/{childUserId}", null, Map.of("childUserId", "kid2"), dad, null));
        assertEquals(ErrorCode.NOT_FOUND, foreignGet.code());

        // 写：dad PUT kid2 → 404；dad DELETE kid2 → 404（数据不动）
        ApiException foreignPut = assertThrows(ApiException.class,
                () -> invoke("PUT", "/api/parental/policies/{childUserId}", null, Map.of("childUserId", "kid2"), dad, "{\"enabled\":false}"));
        assertEquals(ErrorCode.NOT_FOUND, foreignPut.code());
        ApiException foreignDelete = assertThrows(ApiException.class,
                () -> invoke("DELETE", "/api/parental/policies/{childUserId}", null, Map.of("childUserId", "kid2"), dad, null));
        assertEquals(ErrorCode.NOT_FOUND, foreignDelete.code());
        assertNotNull(store.getPolicy("kid2"), "越权写不伤数据");

        // 管内在权：dad PUT kid1 成功
        HttpExchange ownPut = invoke("PUT", "/api/parental/policies/{childUserId}", null,
                Map.of("childUserId", "kid1"), dad, "{\"enabled\":false}");
        assertEquals(200, statusOf(ownPut));

        // 守护关系 revoked → 立即脱钩（404）
        data.mapper(FamilyChildMapper.class).updateStatus(findLink("dad", "kid1").getId(), "revoked", LocalDateTime.now());
        ApiException afterRevoke = assertThrows(ApiException.class,
                () -> invoke("GET", "/api/parental/policies/{childUserId}", null, Map.of("childUserId", "kid1"), dad, null));
        assertEquals(ErrorCode.NOT_FOUND, afterRevoke.code());
    }

    // ---------- 422 参数越界（分册1 §3.1） ----------

    @Test
    @DisplayName("422 闭集校验：分钟数 0-1440/分级 1-3/PIN 4~6 位/域闭集/时段窗结构")
    void validationClosedSets() throws Exception {
        Principal admin = admin("dad");
        String child = "kid1";
        String path = "/api/parental/policies/{childUserId}";
        Map<String, String> vars = Map.of("childUserId", child);
        // 分钟数越界
        assertValidation(422, () -> invoke("PUT", path, null, vars, admin, "{\"dailyLimitMinutes\":1441}"));
        assertValidation(422, () -> invoke("PUT", path, null, vars, admin, "{\"dailyLimitMinutes\":-1}"));
        assertValidation(422, () -> invoke("PUT", path, null, vars, admin, "{\"extensionMinutes\":1441}"));
        // 分级闭集 1~3
        assertValidation(422, () -> invoke("PUT", path, null, vars, admin, "{\"maxAgeRating\":4}"));
        assertValidation(422, () -> invoke("PUT", path, null, vars, admin, "{\"maxAgeRating\":0}"));
        // 域闭集
        assertValidation(422, () -> invoke("PUT", path, null, vars, admin, "{\"allowedDomains\":[\"hacking\"]}"));
        // 时段窗结构：days 越界/endMin<startMin/非数组
        assertValidation(422, () -> invoke("PUT", path, null, vars, admin, "{\"windows\":[{\"days\":[0],\"startMin\":600,\"endMin\":1260}]}"));
        assertValidation(422, () -> invoke("PUT", path, null, vars, admin, "{\"windows\":[{\"days\":[8],\"startMin\":600,\"endMin\":1260}]}"));
        assertValidation(422, () -> invoke("PUT", path, null, vars, admin, "{\"windows\":[{\"days\":[6],\"startMin\":1260,\"endMin\":600}]}"));
        assertValidation(422, () -> invoke("PUT", path, null, vars, admin, "{\"windows\":{}}"));
        // enabled 非布尔
        assertValidation(422, () -> invoke("PUT", path, null, vars, admin, "{\"enabled\":\"yes\"}"));
        // PIN 格式（设 PIN 口）
        invoke("PUT", path, null, vars, admin, "{\"enabled\":true}");
        String pinPath = "/api/parental/policies/{childUserId}/pin";
        assertValidation(422, () -> invoke("PUT", pinPath, null, vars, admin, "{\"pin\":\"123\"}"));
        assertValidation(422, () -> invoke("PUT", pinPath, null, vars, admin, "{\"pin\":\"1234567\"}"));
        assertValidation(422, () -> invoke("PUT", pinPath, null, vars, admin, "{\"pin\":\"abcd\"}"));
        assertValidation(422, () -> invoke("POST", "/api/parental/pin/verify", null, Map.of(), plain(child), "{\"pin\":\"12\"}"));
        // 非法 JSON → 400
        ApiException malformed = assertThrows(ApiException.class,
                () -> invoke("PUT", path, null, vars, admin, "{not json"));
        assertEquals(ErrorCode.BAD_REQUEST, malformed.code());
        assertEquals(400, malformed.httpStatus());
    }
    // ---------- PIN 设/校验/限流（端点口径；批准提案③） ----------

    @Test
    @DisplayName("PIN：设 PIN 后 pinSet=true 且明文/哈希永不回显；verify 成功 grant{extension,30}；3 次失败后 429")
    void pinFlowAndRateLimit() throws Exception {
        Principal admin = admin("dad");
        Principal kid = plain("kid1");
        String policyPath = "/api/parental/policies/{childUserId}";
        Map<String, String> vars = Map.of("childUserId", "kid1");
        invoke("PUT", policyPath, null, vars, admin, "{\"enabled\":true}");

        // 设 PIN
        HttpExchange setPin = invoke("PUT", "/api/parental/policies/{childUserId}/pin", null, vars, admin, "{\"pin\":\"1234\"}");
        assertEquals(200, statusOf(setPin));
        Map<String, Object> setPinBody = asMap(bodyOf(setPin));
        assertEquals(Boolean.TRUE, setPinBody.get("ok"));
        assertNotNull(setPinBody.get("pinUpdatedAt"));

        // pinSet=true；响应全文不含明文 PIN 与哈希（凭据纪律）
        HttpExchange single = invoke("GET", policyPath, null, vars, admin, null);
        String singleJson = JSON.writeValueAsString(bodyOf(single));
        assertTrue(asMap(bodyOf(single)).containsKey("pinSet"));
        assertEquals(Boolean.TRUE, asMap(bodyOf(single)).get("pinSet"));
        assertFalse(singleJson.contains("1234"), "PIN 明文永不出");
        assertFalse(singleJson.contains("argon2"), "PIN 哈希永不出");
        assertFalse(singleJson.contains("pinHash"), "pinHash 字段不出");

        // verify 成功：grant{type=extension,minutes=30,validUntil}（恰 30min 口径，R2:95）
        HttpExchange ok = invoke("POST", "/api/parental/pin/verify", null, Map.of(), kid, "{\"pin\":\"1234\"}");
        assertEquals(200, statusOf(ok));
        Map<String, Object> okBody = asMap(bodyOf(ok));
        assertEquals(Boolean.TRUE, okBody.get("ok"));
        Map<String, Object> grant = asMap(okBody.get("grant"));
        assertEquals("extension", grant.get("type"));
        assertEquals(30, ((Number) grant.get("minutes")).intValue());
        assertNotNull(grant.get("validUntil"));

        // 错误 PIN → 403 ×3（第 3 次失败落库冷却 30s；失败本身仍 403）
        for (int i = 0; i < 3; i++) {
            ApiException wrong = assertThrows(ApiException.class,
                    () -> invoke("POST", "/api/parental/pin/verify", null, Map.of(), kid, "{\"pin\":\"9999\"}"));
            assertEquals(ErrorCode.FORBIDDEN, wrong.code(), "错误 PIN=403（第 " + (i + 1) + " 次）");
        }
        // 冷却窗口内正确 PIN 也 429（限流态落库，不校验不发放）
        ApiException locked = assertThrows(ApiException.class,
                () -> invoke("POST", "/api/parental/pin/verify", null, Map.of(), kid, "{\"pin\":\"1234\"}"));
        assertEquals(ErrorCode.RATE_LIMITED, locked.code());

        // 审计：pin_set ×1 + pin_verify_ok ×1 + extension_grant ×1 + pin_verify_fail ×3
        List<com.bb_docs.hermitix.parental.model.ParentalAuditEvent> events = store.listAudit("kid1", 0, 20);
        assertEquals(1, events.stream().filter(e -> "pin_set".equals(e.getAction())).count());
        assertEquals(1, events.stream().filter(e -> "pin_verify_ok".equals(e.getAction())).count());
        assertEquals(1, events.stream().filter(e -> "extension_grant".equals(e.getAction())).count());
        assertEquals(3, events.stream().filter(e -> "pin_verify_fail".equals(e.getAction())).count());
    }
    // ---------- 客户端面：policy/me（Q9 回落 + 守护人代理） ----------

    @Test
    @DisplayName("policy/me：无策略行回落 Q9 终签默认；有行按行；守护人代理需管理范围否则 404")
    @SuppressWarnings("unchecked")
    void policyMeFallbackAndProxy() throws Exception {
        // 无策略行 → Q9 终签默认（R4:127：总开关关/60min/周末 10:00-21:00=600/1260）
        HttpExchange me = invoke("GET", "/api/parental/policy/me", null, Map.of(), plain("kid1"), null);
        Map<String, Object> q9 = asMap(bodyOf(me));
        assertEquals(Boolean.FALSE, q9.get("enabled"));
        assertEquals(60, ((Number) q9.get("dailyLimitMinutes")).intValue());
        assertEquals(30, ((Number) q9.get("extensionMinutes")).intValue());
        List<Map<String, Object>> windows = (List<Map<String, Object>>) q9.get("windows");
        assertEquals(1, windows.size());
        assertEquals(List.of(6, 7), windows.get(0).get("days"), "周末=ISO 6/7");
        assertEquals(600, ((Number) windows.get(0).get("startMin")).intValue());
        assertEquals(1260, ((Number) windows.get(0).get("endMin")).intValue());
        assertEquals(List.of(), q9.get("allowedDomains"));
        assertNull(q9.get("maxAgeRating"));
        assertEquals(Boolean.FALSE, q9.get("pinSet"));
        assertEquals(0, ((Number) q9.get("rev")).intValue());
        assertFalse(q9.containsKey("childUserId"), "客户端面形状无 childUserId（分册1 §3.3）");

        // 有策略行 → 按行回
        store.putPolicy("kid1", new ParentalStore.PolicyDraft(true, 45, 30, null, "[\"media\"]", 2), "dad", LocalDateTime.now());
        HttpExchange withPolicy = invoke("GET", "/api/parental/policy/me", null, Map.of(), plain("kid1"), null);
        Map<String, Object> row = asMap(bodyOf(withPolicy));
        assertEquals(Boolean.TRUE, row.get("enabled"));
        assertEquals(45, ((Number) row.get("dailyLimitMinutes")).intValue());
        assertEquals(List.of("media"), row.get("allowedDomains"));
        assertEquals(2, ((Number) row.get("maxAgeRating")).intValue());

        // 守护人代理：dad 管 kid1（active）→ 可代理；kid2 非在管 → 404；mom 管 kid2 → 代理 kid1=404
        link("dad", "kid1");
        link("mom", "kid2");
        store.putPolicy("kid2", new ParentalStore.PolicyDraft(true, 30, 30, null, null, null), "dad", LocalDateTime.now());
        HttpExchange proxyOk = invoke("GET", "/api/parental/policy/me", "childUserId=kid1", Map.of(), plain("dad"), null);
        assertEquals(200, statusOf(proxyOk));
        assertEquals(45, ((Number) asMap(bodyOf(proxyOk)).get("dailyLimitMinutes")).intValue(), "代理回在管儿童策略");
        ApiException proxyForeign = assertThrows(ApiException.class,
                () -> invoke("GET", "/api/parental/policy/me", "childUserId=kid2", Map.of(), plain("dad"), null));
        assertEquals(ErrorCode.NOT_FOUND, proxyForeign.code(), "非在管儿童=404（未决项#7 B2 定稿）");
        ApiException proxyMom = assertThrows(ApiException.class,
                () -> invoke("GET", "/api/parental/policy/me", "childUserId=kid1", Map.of(), plain("mom"), null));
        assertEquals(ErrorCode.NOT_FOUND, proxyMom.code());
        // admin 代理任意儿童
        HttpExchange adminProxy = invoke("GET", "/api/parental/policy/me", "childUserId=kid2", Map.of(), admin("root"), null);
        assertEquals(200, statusOf(adminProxy));
    }

    // ---------- 夹具 ----------

    private static Principal admin(String id) {
        return new Principal(id, id, Set.of("admin"), Set.of("parental:policy:manage"), "dev");
    }

    private static Principal guardianWithPermission(String id) {
        return new Principal(id, id, Set.of("user"), Set.of("parental:policy:manage"), "dev");
    }

    private static Principal plain(String id) {
        return new Principal(id, id, Set.of("user"), Set.of(), "dev");
    }

    private void link(String guardianUserId, String childUserId) {
        FamilyChild row = new FamilyChild();
        row.setId("fc-" + guardianUserId + "-" + childUserId);
        row.setGuardianUserId(guardianUserId);
        row.setChildUserId(childUserId);
        row.setStatus("active");
        row.setCreatedAt(LocalDateTime.now());
        row.setUpdatedAt(LocalDateTime.now());
        data.mapper(FamilyChildMapper.class).insert(row);
    }

    private FamilyChild findLink(String guardianUserId, String childUserId) {
        return data.mapper(FamilyChildMapper.class).findActive(childUserId, guardianUserId);
    }

    private HttpExchange invoke(String method, String template, String query, Map<String, String> pathVars,
                                Principal principal, String body) throws Exception {
        ParentalTestRouter.Route route = router.route(method, template);
        assertNotNull(route, "路由必须注册: " + method + " " + template);
        ParentalTestExchange exchange = new ParentalTestExchange(method, template, query, pathVars, body);
        if (principal != null) {
            exchange.attr(ParentalEndpoints.PRINCIPAL_ATTR, principal);
        }
        router.invoke(route, exchange);
        return exchange;
    }

    private static Object bodyOf(HttpExchange exchange) {
        return ((ParentalTestExchange.CapturedResponse) exchange.response()).body();
    }

    private static int statusOf(HttpExchange exchange) {
        return ((ParentalTestExchange.CapturedResponse) exchange.response()).status();
    }

    @SuppressWarnings("unchecked")
    private static Map<String, Object> asMap(Object body) {
        return (Map<String, Object>) body;
    }

    private static void assertValidation(int expectedStatus, ThrowingRunnable runnable) {
        ApiException failure = assertThrows(ApiException.class, () -> runnable.run());
        assertEquals(ErrorCode.VALIDATION, failure.code());
        assertEquals(expectedStatus, failure.httpStatus());
    }

    @FunctionalInterface
    private interface ThrowingRunnable {
        void run() throws Exception;
    }
}

package com.bb_docs.hermitix.parental;

import com.bb_docs.hermitix.parental.mapper.FamilyChildMapper;
import com.bb_docs.hermitix.parental.mapper.ParentalMappers;
import com.bb_docs.hermitix.parental.model.FamilyChild;
import com.bb_docs.hermitix.parental.model.ParentalUsageDaily;
import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import com.bb_docs.hermitix.server.api.http.HttpExchange;
import com.bb_docs.hermitix.server.api.security.Principal;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import java.time.LocalDate;
import java.time.LocalDateTime;
import java.util.List;
import java.util.Map;
import java.util.Set;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * COM-12 · B5 客户端消费面端点测试（分册1 §3.3 / 分册2 §6 契约冻结口径；lead 任务书 2026-12-16）：
 * ratings/export 全量+增量 / POST usage 本人+幂等重放+代报范围+域级秒数 / audit 查询权限+过滤+分页。
 * 基线零回归：B2/B3 27 例不动，本类为 B5 新增用例（H2 真实迁移+路由级中间件实测，夹具同款）。
 */
class ParentalB5EndpointsTest {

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
        ParentalTestAuthService auth = new ParentalTestAuthService();
        ParentalEndpoints.register(router, store, auth);
        ParentalB5Endpoints.register(router, store, auth);
    }

    @AfterEach
    void tearDown() {
        if (data != null) {
            data.close();
        }
    }

    // ---------- 路由注册 + 401 ----------

    @Test
    @DisplayName("B5 三端点注册（ratings/export + POST usage + audit）且与 B2/B3 既有路由无冲突")
    void b5RoutesRegistered() {
        assertNotNull(router.route("GET", "/api/parental/ratings/export"));
        assertNotNull(router.route("POST", "/api/parental/usage"));
        assertNotNull(router.route("GET", "/api/parental/audit"));
        // 既有路由仍在（同一路由表注册，键值互不覆盖）
        assertNotNull(router.route("GET", "/api/parental/ratings"));
        assertNotNull(router.route("GET", "/api/parental/usage"));
        assertNotNull(router.route("GET", "/api/parental/policy/me"));
    }

    @Test
    @DisplayName("B5 未登录 401：三端点无 Principal attr → guard 短路")
    void b5UnauthenticatedGets401() {
        assertThrows(ApiException.class, () -> invoke("GET", "/api/parental/ratings/export", null, Map.of(), null, null));
        assertThrows(ApiException.class, () -> invoke("POST", "/api/parental/usage", null, Map.of(), null, "{}"));
        ApiException auditError = assertThrows(ApiException.class,
                () -> invoke("GET", "/api/parental/audit", null, Map.of(), null, null));
        assertEquals(ErrorCode.UNAUTHORIZED, auditError.code());
    }

    // ---------- GET /ratings/export（客户端分级拉取；MED-08 衔接） ----------

    @Test
    @DisplayName("ratings/export 全量：仅 guard（无权限点可拉）/域过滤/水位 rev/item 形状/deleted 恒空/exportedAt")
    void ratingsExportFull() throws Exception {
        store.setRating("media", "m1", 2, "dad", LocalDateTime.now());
        store.setRating("media", "m2", 3, "dad", LocalDateTime.now());
        store.setRating("book", "b1", 1, "dad", LocalDateTime.now());
        // 普通 kid（无权限点）可拉：客户端面仅 guard——本地过滤数据面（分册1 §3.3）
        HttpExchange all = invoke("GET", "/api/parental/ratings/export", null, Map.of(), plain("kid1"), null);
        Map<String, Object> allBody = asMap(bodyOf(all));
        assertNull(allBody.get("domain"), "缺省 domain=全域回显 null");
        assertEquals(3, ((List<?>) allBody.get("items")).size());
        assertEquals(0L, ((Number) allBody.get("rev")).longValue(), "水位=范围内 max rev（全 rev=0）");
        assertEquals(List.of(), allBody.get("deleted"), "v1 无 tombstone：deleted 恒空");
        assertNotNull(allBody.get("exportedAt"));
        Map<String, Object> item = asMap(((List<?>) allBody.get("items")).get(0));
        assertEquals(Set.of("domain", "itemId", "ageRating", "rev", "updatedAt"), item.keySet());
        // 域过滤
        HttpExchange media = invoke("GET", "/api/parental/ratings/export", "domain=media", Map.of(), plain("kid1"), null);
        Map<String, Object> mediaBody = asMap(bodyOf(media));
        assertEquals("media", mediaBody.get("domain"));
        assertEquals(2, ((List<?>) mediaBody.get("items")).size());
        // 非法域 422（闭集）
        assertValidation(422, () -> invoke("GET", "/api/parental/ratings/export", "domain=hacking", Map.of(), plain("kid1"), null));
    }

    @Test
    @DisplayName("ratings/export 增量：sinceRev 命中 rev>水位或 rev=0 新建条目（超集）；水位推进；非法 sinceRev 422")
    void ratingsExportIncremental() throws Exception {
        store.setRating("media", "m1", 2, "dad", LocalDateTime.now());
        store.setRating("media", "m2", 1, "dad", LocalDateTime.now());
        // 首次全量（水位=0）
        HttpExchange full = invoke("GET", "/api/parental/ratings/export", "domain=media", Map.of(), plain("kid1"), null);
        assertEquals(0L, ((Number) asMap(bodyOf(full)).get("rev")).longValue());
        // 会话内变化：m1 更新（rev=1）+ 新条目 m3（rev=0）
        store.setRating("media", "m1", 3, "dad", LocalDateTime.now());
        store.setRating("media", "m3", 2, "dad", LocalDateTime.now());
        // 增量 sinceRev=0：m1（rev>0）+ m3/m2（rev=0 新建/未更新——超集口径，客户端幂等应用）
        HttpExchange inc = invoke("GET", "/api/parental/ratings/export", "domain=media&sinceRev=0", Map.of(), plain("kid1"), null);
        Map<String, Object> incBody = asMap(bodyOf(inc));
        assertEquals(3, ((List<?>) incBody.get("items")).size());
        assertEquals(1L, ((Number) incBody.get("rev")).longValue(), "水位推进至 max rev=1");
        // 增量 sinceRev=1：rev>1 无 → 仅 rev=0 规则命中 m2/m3；m1（rev=1，已更新条目）不再下发
        HttpExchange inc2 = invoke("GET", "/api/parental/ratings/export", "domain=media&sinceRev=1", Map.of(), plain("kid1"), null);
        List<?> inc2Items = (List<?>) asMap(bodyOf(inc2)).get("items");
        assertEquals(2, inc2Items.size(), "rev=1 条目不再下发；rev=0 条目（m2/m3）超集命中");
        assertTrue(inc2Items.stream().map(Object::toString).noneMatch(s -> s.contains("\"itemId\":\"m1\"")),
                "已更新条目 m1（rev=1）不重复下发");
        // 空范围增量：空 items + 水位 0
        HttpExchange emptyInc = invoke("GET", "/api/parental/ratings/export", "domain=book&sinceRev=0", Map.of(), plain("kid1"), null);
        assertEquals(0, ((List<?>) asMap(bodyOf(emptyInc)).get("items")).size());
        assertEquals(0L, ((Number) asMap(bodyOf(emptyInc)).get("rev")).longValue());
        // 非法 sinceRev 422
        assertValidation(422, () -> invoke("GET", "/api/parental/ratings/export", "sinceRev=abc", Map.of(), plain("kid1"), null));
        assertValidation(422, () -> invoke("GET", "/api/parental/ratings/export", "sinceRev=-1", Map.of(), plain("kid1"), null));
    }

    // ---------- POST /usage（客户端使用上报；分册2 §6.3） ----------

    @Test
    @DisplayName("POST usage 本人上报：perDomainSeconds 写域级秒数；响应仅 {ok}（隐私口径：无 per-item 字段）")
    void postUsageSelfReport() throws Exception {
        LocalDate today = LocalDate.now();
        HttpExchange ok = invoke("POST", "/api/parental/usage", null, Map.of(), plain("kid1"),
                "{\"date\":\"" + today + "\",\"perDomainSeconds\":{\"media\":120,\"learn\":60}}");
        assertEquals(200, statusOf(ok));
        Map<String, Object> okBody = asMap(bodyOf(ok));
        assertEquals(Set.of("ok"), okBody.keySet(), "响应 data 仅 ok（隐私形状）");
        assertEquals(Boolean.TRUE, okBody.get("ok"));
        List<ParentalUsageDaily> rows = store.listUsage("kid1", today, today);
        assertEquals(2, rows.size());
        assertEquals(120, secondsOf("kid1", today, "media").intValue());
        assertEquals(60, secondsOf("kid1", today, "learn").intValue());
        // 上限边界 86400 通过
        assertEquals(200, statusOf(invoke("POST", "/api/parental/usage", null, Map.of(), plain("kid1"),
                "{\"date\":\"" + today + "\",\"perDomainSeconds\":{\"games\":86400}}")));
        assertEquals(86400, secondsOf("kid1", today, "games").intValue());
    }

    @Test
    @DisplayName("POST usage 幂等重放：同 (child,date,domain) 覆盖语义不重复计数；纠正报告覆盖旧值；单域简写")
    void postUsageIdempotentReplay() throws Exception {
        LocalDate today = LocalDate.now();
        String body = "{\"date\":\"" + today + "\",\"perDomainSeconds\":{\"media\":120}}";
        // 首报 + outbox 重放（同报文两次）→ 不重复累加（覆盖语义，分册2 §6.3）
        invoke("POST", "/api/parental/usage", null, Map.of(), plain("kid1"), body);
        invoke("POST", "/api/parental/usage", null, Map.of(), plain("kid1"), body);
        assertEquals(120, secondsOf("kid1", today, "media").intValue(), "重放不重复计数");
        // 纠正报告（客户端为计数权威）→ 覆盖旧值
        invoke("POST", "/api/parental/usage", null, Map.of(), plain("kid1"),
                "{\"date\":\"" + today + "\",\"perDomainSeconds\":{\"media\":150}}");
        assertEquals(150, secondsOf("kid1", today, "media").intValue(), "纠正报告覆盖");
        // 单域简写形状 {date,domain,seconds}
        invoke("POST", "/api/parental/usage", null, Map.of(), plain("kid1"),
                "{\"date\":\"" + today + "\",\"domain\":\"learn\",\"seconds\":45}");
        assertEquals(45, secondsOf("kid1", today, "learn").intValue());
        // 多日分别落行（outbox 跨日补报=逐日一报文）
        invoke("POST", "/api/parental/usage", null, Map.of(), plain("kid1"),
                "{\"date\":\"" + today.minusDays(1) + "\",\"perDomainSeconds\":{\"media\":30}}");
        assertEquals(30, secondsOf("kid1", today.minusDays(1), "media").intValue());
    }

    @Test
    @DisplayName("POST usage 代报范围：本人显式 OK；守护人在管 OK；非在管/越权守护人 404（G16）；admin 任意")
    void postUsageProxyScope() throws Exception {
        LocalDate today = LocalDate.now();
        link("dad", "kid1");
        link("mom", "kid2");
        String dateField = "\"date\":\"" + today + "\"";
        // 本人显式 childUserId=本人 → 放行
        assertEquals(200, statusOf(invoke("POST", "/api/parental/usage", null, Map.of(), plain("kid1"),
                "{\"childUserId\":\"kid1\"," + dateField + ",\"perDomainSeconds\":{\"media\":10}}")));
        // 守护人在管代报 → OK（写入 kid1）
        assertEquals(200, statusOf(invoke("POST", "/api/parental/usage", null, Map.of(), plain("dad"),
                "{\"childUserId\":\"kid1\"," + dateField + ",\"perDomainSeconds\":{\"learn\":30}}")));
        // 守护人非在管代报 → 404（G16 不泄露）
        ApiException foreign = assertThrows(ApiException.class, () -> invoke("POST", "/api/parental/usage", null,
                Map.of(), plain("dad"),
                "{\"childUserId\":\"kid2\"," + dateField + ",\"perDomainSeconds\":{\"media\":10}}"));
        assertEquals(ErrorCode.NOT_FOUND, foreign.code());
        // 越权守护人（mom 管 kid2，代报 kid1）→ 404
        assertThrows(ApiException.class, () -> invoke("POST", "/api/parental/usage", null, Map.of(), plain("mom"),
                "{\"childUserId\":\"kid1\"," + dateField + ",\"perDomainSeconds\":{\"media\":10}}"));
        // admin 任意代报
        assertEquals(200, statusOf(invoke("POST", "/api/parental/usage", null, Map.of(), adminWithPermission("root"),
                "{\"childUserId\":\"kid2\"," + dateField + ",\"perDomainSeconds\":{\"media\":70}}")));
        // 数据面：各写入落对应儿童（互不串写）
        assertEquals(10, secondsOf("kid1", today, "media").intValue());
        assertEquals(30, secondsOf("kid1", today, "learn").intValue());
        assertEquals(70, secondsOf("kid2", today, "media").intValue());
    }

    @Test
    @DisplayName("POST usage 422 校验：未来日期/缺 date/非法日期/域闭集/秒数越界/空条目/双形状并存/非整数；缺请求体 400")
    void postUsageValidation() throws Exception {
        Principal kid = plain("kid1");
        String today = LocalDate.now().toString();
        String future = LocalDate.now().plusDays(1).toString();
        assertValidation(422, () -> invoke("POST", "/api/parental/usage", null, Map.of(), kid,
                "{\"date\":\"" + future + "\",\"perDomainSeconds\":{\"media\":1}}"));
        assertValidation(422, () -> invoke("POST", "/api/parental/usage", null, Map.of(), kid,
                "{\"perDomainSeconds\":{\"media\":1}}"));
        assertValidation(422, () -> invoke("POST", "/api/parental/usage", null, Map.of(), kid,
                "{\"date\":\"not-a-date\",\"perDomainSeconds\":{\"media\":1}}"));
        assertValidation(422, () -> invoke("POST", "/api/parental/usage", null, Map.of(), kid,
                "{\"date\":\"" + today + "\",\"perDomainSeconds\":{\"hacking\":1}}"));
        assertValidation(422, () -> invoke("POST", "/api/parental/usage", null, Map.of(), kid,
                "{\"date\":\"" + today + "\",\"perDomainSeconds\":{\"media\":-1}}"));
        assertValidation(422, () -> invoke("POST", "/api/parental/usage", null, Map.of(), kid,
                "{\"date\":\"" + today + "\",\"perDomainSeconds\":{\"media\":86401}}"));
        assertValidation(422, () -> invoke("POST", "/api/parental/usage", null, Map.of(), kid,
                "{\"date\":\"" + today + "\",\"perDomainSeconds\":{}}"));
        assertValidation(422, () -> invoke("POST", "/api/parental/usage", null, Map.of(), kid,
                "{\"date\":\"" + today + "\",\"perDomainSeconds\":{\"media\":\"120\"}}"));
        assertValidation(422, () -> invoke("POST", "/api/parental/usage", null, Map.of(), kid,
                "{\"date\":\"" + today + "\",\"perDomainSeconds\":{\"media\":1},\"domain\":\"media\",\"seconds\":2}"));
        assertValidation(422, () -> invoke("POST", "/api/parental/usage", null, Map.of(), kid,
                "{\"date\":\"" + today + "\"}"));
        assertValidation(422, () -> invoke("POST", "/api/parental/usage", null, Map.of(), kid,
                "{\"childUserId\":123,\"date\":\"" + today + "\",\"perDomainSeconds\":{\"media\":1}}"));
        // 缺请求体 → 400
        ApiException malformed = assertThrows(ApiException.class,
                () -> invoke("POST", "/api/parental/usage", null, Map.of(), kid, null));
        assertEquals(ErrorCode.BAD_REQUEST, malformed.code());
        assertEquals(400, malformed.httpStatus());
    }

    // ---------- GET /audit（治理审计查询） ----------

    @Test
    @DisplayName("audit 查询：权限门槛（plain 403）+ admin 全量（含跨儿童事件）+ 过滤（child/action/时间）+ 分页钳制")
    @SuppressWarnings("unchecked")
    void auditQueryPermissionAndFilters() throws Exception {
        // 数据准备：policy_update(kid1) + rating_set（跨儿童 NULL child，store 直接播种免 rating:manage 权限点）+ pin_set(kid1)
        Principal admin = adminWithPermission("root");
        invoke("PUT", "/api/parental/policies/{childUserId}", null, Map.of("childUserId", "kid1"), admin,
                "{\"enabled\":true}");
        store.setRating("media", "m1", 2, "root", LocalDateTime.now());
        invoke("PUT", "/api/parental/policies/{childUserId}/pin", null, Map.of("childUserId", "kid1"), admin,
                "{\"pin\":\"1234\"}");
        // 普通用户（无权限点）→ 403（audit 范式）
        ApiException forbidden = assertThrows(ApiException.class,
                () -> invoke("GET", "/api/parental/audit", null, Map.of(), plain("kid1"), null));
        assertEquals(ErrorCode.FORBIDDEN, forbidden.code());
        assertEquals(403, forbidden.httpStatus());
        // admin 全量：policy_update×1 + rating_set×1 + pin_set×1 = 3（含 NULL child 跨儿童事件）
        HttpExchange all = invoke("GET", "/api/parental/audit", null, Map.of(), admin, null);
        Map<String, Object> allBody = asMap(bodyOf(all));
        assertEquals(3, ((Number) allBody.get("total")).intValue());
        List<Map<String, Object>> events = (List<Map<String, Object>>) allBody.get("events");
        assertTrue(events.stream().anyMatch(ev -> ev.get("childUserId") == null && "rating_set".equals(ev.get("action"))),
                "admin 可见跨儿童注册表事件");
        // 事件形状（action/actor/target/detail/at）
        Map<String, Object> event = events.stream().filter(ev -> "policy_update".equals(ev.get("action"))).findFirst().orElseThrow();
        assertEquals(Set.of("id", "childUserId", "actorUserId", "action", "detail", "occurredAt"), event.keySet());
        assertEquals("kid1", event.get("childUserId"));
        assertEquals("root", event.get("actorUserId"));
        assertEquals("kid1", asMap(event.get("detail")).get("childUserId"), "detail 解析为对象（target=儿童）");
        assertNotNull(event.get("occurredAt"));
        // childUserId 过滤：仅 kid1 事件（rating_set 排除）
        HttpExchange kidFiltered = invoke("GET", "/api/parental/audit", "childUserId=kid1", Map.of(), admin, null);
        assertEquals(2, ((Number) asMap(bodyOf(kidFiltered)).get("total")).intValue());
        // action 过滤
        HttpExchange pinOnly = invoke("GET", "/api/parental/audit", "action=pin_set", Map.of(), admin, null);
        assertEquals(1, ((Number) asMap(bodyOf(pinOnly)).get("total")).intValue());
        // 时间过滤：明日窗口 → 空
        HttpExchange futureWindow = invoke("GET", "/api/parental/audit", "from=" + LocalDate.now().plusDays(1),
                Map.of(), admin, null);
        assertEquals(0, ((Number) asMap(bodyOf(futureWindow)).get("total")).intValue());
        // 分页钳制（audit 范式：size 1~200，非法回落缺省）
        HttpExchange clamped = invoke("GET", "/api/parental/audit", "size=1000", Map.of(), admin, null);
        assertEquals(200, ((Number) asMap(bodyOf(clamped)).get("size")).intValue());
        HttpExchange tiny = invoke("GET", "/api/parental/audit", "size=0", Map.of(), admin, null);
        assertEquals(1, ((Number) asMap(bodyOf(tiny)).get("size")).intValue());
        // 分页翻页：page=2 size=2 → 第 2 页 1 条（total=3）
        HttpExchange page2 = invoke("GET", "/api/parental/audit", "page=2&size=2", Map.of(), admin, null);
        assertEquals(1, ((List<?>) asMap(bodyOf(page2)).get("events")).size());
        assertEquals(3, ((Number) asMap(bodyOf(page2)).get("total")).intValue());
        // 非法时间 422 / from 晚于 to 422
        assertValidation(422, () -> invoke("GET", "/api/parental/audit", "from=not-a-date", Map.of(), admin, null));
        assertValidation(422, () -> invoke("GET", "/api/parental/audit",
                "from=" + LocalDate.now() + "&to=" + LocalDate.now().minusDays(1), Map.of(), admin, null));
    }

    @Test
    @DisplayName("audit 查询守护人范围：仅在管儿童事件；跨儿童事件（NULL child）不可见；越范围 childUserId=404；无在管儿童=空页")
    void auditQueryGuardianScope() throws Exception {
        link("dad", "kid1");
        link("mom", "kid2");
        Principal admin = adminWithPermission("root");
        invoke("PUT", "/api/parental/policies/{childUserId}", null, Map.of("childUserId", "kid1"), admin,
                "{\"enabled\":true}");
        invoke("PUT", "/api/parental/policies/{childUserId}", null, Map.of("childUserId", "kid2"), admin,
                "{\"enabled\":true}");
        store.setRating("media", "m1", 2, "root", LocalDateTime.now());
        Principal dadGuardian = guardianWith("dad", "parental:policy:manage");
        // dad 仅见 kid1 事件（policy_update×1）；rating_set（NULL child）不可见
        HttpExchange dadView = invoke("GET", "/api/parental/audit", null, Map.of(), dadGuardian, null);
        Map<String, Object> dadBody = asMap(bodyOf(dadView));
        assertEquals(1, ((Number) dadBody.get("total")).intValue());
        assertEquals("kid1", asMap(((List<?>) dadBody.get("events")).get(0)).get("childUserId"));
        // 越范围 childUserId → 404（G16 不泄露）
        ApiException foreign = assertThrows(ApiException.class,
                () -> invoke("GET", "/api/parental/audit", "childUserId=kid2", Map.of(), dadGuardian, null));
        assertEquals(ErrorCode.NOT_FOUND, foreign.code());
        // 无在管儿童的守护人 → 空页 total=0（不泄露任何事件）
        Principal soloGuardian = guardianWith("uncle", "parental:policy:manage");
        HttpExchange emptyView = invoke("GET", "/api/parental/audit", null, Map.of(), soloGuardian, null);
        assertEquals(0, ((Number) asMap(bodyOf(emptyView)).get("total")).intValue());
        assertEquals(0, ((List<?>) asMap(bodyOf(emptyView)).get("events")).size());
    }

    // ---------- 夹具（ParentalEndpointsTest 同款） ----------

    private static Principal adminWithPermission(String id) {
        return new Principal(id, id, Set.of("admin"), Set.of("parental:policy:manage"), "dev");
    }

    private static Principal guardianWith(String id, String... permissions) {
        return new Principal(id, id, Set.of("user"), Set.of(permissions), "dev");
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

    private Integer secondsOf(String childUserId, LocalDate date, String domain) {
        return store.listUsage(childUserId, date, date).stream()
                .filter(row -> domain.equals(row.getDomain()))
                .findFirst()
                .orElseThrow()
                .getSeconds();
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
        ApiException failure = assertThrows(ApiException.class, runnable::run);
        assertEquals(ErrorCode.VALIDATION, failure.code());
        assertEquals(expectedStatus, failure.httpStatus());
    }

    @FunctionalInterface
    private interface ThrowingRunnable {
        void run() throws Exception;
    }
}

package com.bb_docs.hermitix.learn;

import com.bb_docs.hermitix.learn.mapper.CourseMemberMapper;
import com.bb_docs.hermitix.learn.mapper.LearnMappers;
import com.bb_docs.hermitix.learn.mapper.LmsMappers;
import com.bb_docs.hermitix.learn.model.CourseMember;
import com.bb_docs.hermitix.learn.service.LearnGuard;
import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import com.bb_docs.hermitix.server.api.http.HttpExchange;
import com.bb_docs.hermitix.server.api.security.Principal;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import java.time.LocalDateTime;
import java.util.HashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.UUID;
import java.util.stream.Collectors;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * LRN-20 实施批（L1）：课程适龄过滤三门禁 H2 正反集（分册1 §2 案 A 服务端单源/§4 过滤应用点；
 * 分册2 §6 L1 验证口径=FM-COM-12 回归集扩展：越级拦截 100%（列表/详情/enroll 三门禁）+ 误拦截 0
 * （fail-open 全口径））。治理面经 LearnTestParentalGovernance 桩（数据口径与 parental 实现一致；
 * 真实实现+content_rating 同源由 parental 模块 ParentalGovernanceServiceTest 实证；跨插件端到端=dev01 待验证）。
 *
 * <p>三门禁=GET /api/learn/courses 列表过滤 + GET /courses/{id} 详情 404 同形 + POST /courses/{id}/enroll
 * 报名门禁（防深链）；判定单一 helper（LmsSupport.kidCourseCap/kidCourseVisible）=构造性同源；
 * 进度/作业/考试端点不加门禁（不追溯剥夺，分册1 §4 口径决策）。信封=data（fe-fm 教训）。</p>
 */
class LearnLmsKidFilterTest {

    private static final String KID = "kid1";
    private static final String OWNER = "u1";
    private static final String OTHER = "u2";

    private LearnH2DataAccess data;
    private LearnTestRouter router;
    private LearnTestParentalGovernance governance;

    @BeforeEach
    void setUp() {
        data = LearnH2DataAccess.start();
        data.migrate(List.of(LearnH2DataAccess.MIGRATION_LOCATION), LearnH2DataAccess.HISTORY_TABLE);
        data.registerMappers(LearnMappers.all());
        data.registerMappers(LmsMappers.all());
        governance = new LearnTestParentalGovernance();
        router = new LearnTestRouter();
        LearnEndpoints.Ctx ctx = new LearnEndpoints.Ctx(data, new LearnTestAuthService(), null, governance);
        LmsCourseEndpoints.register(router, ctx);
        LmsEnrollmentEndpoints.register(router, ctx);
    }

    @AfterEach
    void tearDown() {
        if (data != null) {
            data.close();
        }
    }

    // ---------- 列表过滤 ----------

    @Test
    @DisplayName("kid 列表过滤：越级（ageRating>cap）不出现；允许分级+未分级可见；自有课程不豁免")
    @SuppressWarnings("unchecked")
    void kidListFiltersOverRating() throws Exception {
        governance.managedChild(KID, 1);
        String cLow = createCourse(OWNER, "低分级课", "family");
        String cHigh = createCourse(OWNER, "高分级课", "family");
        String cNone = createCourse(OWNER, "未分级课", "family");
        governance.rating("learn", cLow, 1);
        governance.rating("learn", cHigh, 2); // cap=1 → 越级
        for (String courseId : List.of(cLow, cHigh, cNone)) {
            seedMember(courseId, KID);
        }
        // kid 自有越级课程：owner 行不豁免（列表统一可见性规则，口径决策登记索引 §6）
        String cOwn = createCourse(KID, "自己的高分级课", "family");
        governance.rating("learn", cOwn, 3);

        HttpExchange list = call("GET", "/api/learn/courses", null, Map.of(), null, KID);
        assertEquals(200, status(list));
        Set<String> visible = itemIds(list);
        assertEquals(Set.of(cLow, cNone), visible, "kid 只见 ageRating≤cap + 未分级（越级/自有越级均不出现）");

        // 未分级 fail-open 显式口径：cNone 无分级行=可见（误拦截 0）
        assertTrue(visible.contains(cNone), "未分级课程必须可见（fail-open，批准提案②）");
    }

    // ---------- 详情 404 同形 ----------

    @Test
    @DisplayName("kid 详情门禁：越级课程 404 与不存在同形（G16 不泄露）；允许分级/未分级 200")
    void kidDetailGate404SameShape() throws Exception {
        governance.managedChild(KID, 1);
        String cLow = createCourse(OWNER, "低分级课", "family");
        String cHigh = createCourse(OWNER, "高分级课", "family");
        String cNone = createCourse(OWNER, "未分级课", "family");
        governance.rating("learn", cLow, 1);
        governance.rating("learn", cHigh, 3);

        ApiException blocked = expectFailure(ErrorCode.NOT_FOUND, "GET", "/api/learn/courses/{id}", null,
                Map.of("id", cHigh), null, KID);
        assertTrue(blocked.getMessage().startsWith("课程不存在"), "越级 404 消息不得泄露存在性");
        ApiException missing = expectFailure(ErrorCode.NOT_FOUND, "GET", "/api/learn/courses/{id}", null,
                Map.of("id", "no-such-course"), null, KID);
        assertEquals(missing.getMessage().replace("no-such-course", ""),
                blocked.getMessage().replace(cHigh, ""), "两类 404 消息模板必须同形（G16）");

        assertEquals(200, status(call("GET", "/api/learn/courses/{id}", null, Map.of("id", cLow), null, KID)));
        assertEquals(200, status(call("GET", "/api/learn/courses/{id}", null, Map.of("id", cNone), null, KID)),
                "未分级详情可见（fail-open）");
    }

    // ---------- 报名门禁 ----------

    @Test
    @DisplayName("kid 报名门禁：越级报名 404 同形（防深链绕过）；允许分级/未分级报名 200")
    void kidEnrollGate404() throws Exception {
        governance.managedChild(KID, 1);
        String cLow = createCourse(OWNER, "低分级课", "family");
        String cHigh = createCourse(OWNER, "高分级课", "family");
        String cNone = createCourse(OWNER, "未分级课", "family");
        governance.rating("learn", cLow, 1);
        governance.rating("learn", cHigh, 2);

        ApiException blocked = expectFailure(ErrorCode.NOT_FOUND, "POST", "/api/learn/courses/{id}/enroll", null,
                Map.of("id", cHigh), null, KID);
        ApiException missing = expectFailure(ErrorCode.NOT_FOUND, "POST", "/api/learn/courses/{id}/enroll", null,
                Map.of("id", "no-such-course"), null, KID);
        assertEquals(missing.getMessage().replace("no-such-course", ""),
                blocked.getMessage().replace(cHigh, ""), "报名门禁 404 与不存在同形（G16）");

        assertEquals(200, status(call("POST", "/api/learn/courses/{id}/enroll", null, Map.of("id", cLow), null, KID)));
        assertEquals(200, status(call("POST", "/api/learn/courses/{id}/enroll", null, Map.of("id", cNone), null, KID)),
                "未分级可报名（fail-open）");
    }

    // ---------- 三门禁同源一致性 ----------

    @Test
    @DisplayName("同源一致：kid 列表不可见的课程详情/enroll 必 404；可见者必 200（三门禁同一判定=构造性同源）")
    @SuppressWarnings("unchecked")
    void threeGatesSameSourceConsistency() throws Exception {
        governance.managedChild(KID, 2);
        String cR1 = createCourse(OWNER, "分级1", "family");
        String cR2 = createCourse(OWNER, "分级2", "family");
        String cR3 = createCourse(OWNER, "分级3", "family");
        String cNone = createCourse(OWNER, "未分级", "family");
        governance.rating("learn", cR1, 1);
        governance.rating("learn", cR2, 2);
        governance.rating("learn", cR3, 3); // cap=2 → 越级
        for (String courseId : List.of(cR1, cR2, cR3, cNone)) {
            seedMember(courseId, KID);
        }

        Set<String> visible = itemIds(call("GET", "/api/learn/courses", null, Map.of(), null, KID));
        assertEquals(Set.of(cR1, cR2, cNone), visible, "cap=2：分级1/2+未分级可见，分级3 越级");

        for (String courseId : visible) {
            assertEquals(200, status(call("GET", "/api/learn/courses/{id}", null, Map.of("id", courseId), null, KID)),
                    "列表可见 → 详情必 200（同源）: " + courseId);
            assertEquals(200, status(call("POST", "/api/learn/courses/{id}/enroll", null, Map.of("id", courseId), null, KID)),
                    "列表可见 → 报名必 200（同源）: " + courseId);
        }
        expectFailure(ErrorCode.NOT_FOUND, "GET", "/api/learn/courses/{id}", null, Map.of("id", cR3), null, KID);
        expectFailure(ErrorCode.NOT_FOUND, "POST", "/api/learn/courses/{id}/enroll", null, Map.of("id", cR3), null, KID);
    }

    // ---------- fail-open 全口径 ----------

    @Test
    @DisplayName("fail-open 收敛口径：cap=null（无策略/maxAgeRating=null/enabled=0 收敛点）全可见")
    @SuppressWarnings("unchecked")
    void failOpenCapNullAllVisible() throws Exception {
        // 三种策略口径（无策略行/maxAgeRating=null/enabled=0）在 effectiveChildAgeCap 收敛为 null——
        // 各自的数据面实证见 parental 模块 ParentalGovernanceServiceTest#effectiveCapFailOpen；
        // 本测试实证端点层收敛行为：cap=null → 分级 3 课程同样全可见（误拦截 0）
        governance.managedChild(KID, null);
        String cR3 = createCourse(OWNER, "高分级课", "family");
        governance.rating("learn", cR3, 3);
        seedMember(cR3, KID);

        assertTrue(itemIds(call("GET", "/api/learn/courses", null, Map.of(), null, KID)).contains(cR3),
                "cap=null → 列表全可见（无策略/不限/未启用口径）");
        assertEquals(200, status(call("GET", "/api/learn/courses/{id}", null, Map.of("id", cR3), null, KID)));
        assertEquals(200, status(call("POST", "/api/learn/courses/{id}/enroll", null, Map.of("id", cR3), null, KID)));
    }

    @Test
    @DisplayName("fail-open 防御降级：SPI 缺失（Ctx 三参）/SPI 异常 → 全可见（宁可漏不可误拦）")
    @SuppressWarnings("unchecked")
    void failOpenDegradationPaths() throws Exception {
        String cR3 = createCourse(OWNER, "高分级课", "family");
        governance.rating("learn", cR3, 3);
        seedMember(cR3, KID);

        // ① SPI 缺失（防御降级，分册1 §6）：parental=null 的 Ctx → 不过滤
        LearnTestRouter bareRouter = new LearnTestRouter();
        LearnEndpoints.Ctx bareCtx = new LearnEndpoints.Ctx(data, new LearnTestAuthService(), null);
        LmsCourseEndpoints.register(bareRouter, bareCtx);
        LmsEnrollmentEndpoints.register(bareRouter, bareCtx);
        assertTrue(itemIds(invoke(bareRouter, "GET", "/api/learn/courses", null, Map.of(), null, KID)).contains(cR3),
                "SPI 缺失 → 全可见（fail-open）");

        // ② SPI 运行期异常（硬依赖下不应发生；防御 fail-open）
        governance.managedChild(KID, 1).broken();
        assertTrue(itemIds(call("GET", "/api/learn/courses", null, Map.of(), null, KID)).contains(cR3),
                "SPI 异常 → 全可见（fail-open，宁可漏不可误拦）");
        assertEquals(200, status(call("GET", "/api/learn/courses/{id}", null, Map.of("id", cR3), null, KID)));
    }

    // ---------- 非 kid 全量 ----------

    @Test
    @DisplayName("非 kid 全量：admin/守护人/普通用户（非在管）不过滤——治理存在性不泄露")
    @SuppressWarnings("unchecked")
    void nonKidFullAccess() throws Exception {
        governance.managedChild(KID, 1);
        String cR3 = createCourse(OWNER, "高分级课", "family");
        String cNone = createCourse(OWNER, "未分级课", "family");
        governance.rating("learn", cR3, 3);
        seedMember(cR3, OTHER); // OTHER 为 active 成员 → 其列表含 cR3（非 kid 全量断言对象）

        // owner 非在管 → 全量（含自有越级课程）
        Set<String> ownerVisible = itemIds(call("GET", "/api/learn/courses", null, Map.of(), null, OWNER));
        assertTrue(ownerVisible.contains(cR3), "owner 非 kid → 越级课程可见");
        assertEquals(200, status(call("GET", "/api/learn/courses/{id}", null, Map.of("id", cR3), null, OWNER)));

        // 守护人（dad 在管 kid，但本人非儿童）→ 全量
        assertEquals(200, status(call("GET", "/api/learn/courses/{id}", null, Map.of("id", cR3), null, OTHER)),
                "非 kid 请求者 → 详情全量");
        Set<String> otherVisible = itemIds(call("GET", "/api/learn/courses", null, Map.of(), null, OTHER));
        assertTrue(otherVisible.contains(cR3), "非 kid 成员 → 列表全量");

        // 同一课程：kid 不可见而守护人可见（过滤仅作用于 kid 画像，分册1 §1）
        governance.managedChild(KID, 1);
        assertTrue(!itemIds(call("GET", "/api/learn/courses", null, Map.of(), null, KID)).contains(cR3),
                "kid 同课程不可见（对照）");
    }

    // ---------- 不追溯剥夺 ----------

    @Test
    @DisplayName("不追溯剥夺：后设分级不夺既有报名/进度（进度端点无门禁，分册1 §4 口径决策）")
    @SuppressWarnings("unchecked")
    void existingProgressNotRetroactivelyStripped() throws Exception {
        governance.managedChild(KID, 1);
        String cX = createCourse(OWNER, "先合规课后设分级", "family");
        seedMember(cX, KID);
        assertEquals(200, status(call("POST", "/api/learn/courses/{id}/enroll", null, Map.of("id", cX), null, KID)),
                "未分级时报名合规");
        String chapterId = createChapter(cX, OWNER, "第一章");
        String lessonId = createLesson(chapterId, OWNER, "课时", "reading");

        // 后设分级=3（越级）
        governance.rating("learn", cX, 3);

        // 列表/详情/新报名被过滤（三门禁照常）
        assertTrue(!itemIds(call("GET", "/api/learn/courses", null, Map.of(), null, KID)).contains(cX));
        expectFailure(ErrorCode.NOT_FOUND, "GET", "/api/learn/courses/{id}", null, Map.of("id", cX), null, KID);

        // 但既有报名的进度不受追溯剥夺（SC-L11 步3=「只见」可见性，非追溯剥夺）
        HttpExchange progress = call("PUT", "/api/learn/lessons/{id}/progress", null, Map.of("id", lessonId),
                "{\"status\":\"completed\"}", KID);
        assertEquals(200, status(progress), "已报名课程进度端点不加门禁（不追溯剥夺）");
        HttpExchange progressList = call("GET", "/api/learn/progress", "courseId=" + cX, Map.of(), null, KID);
        assertEquals(200, status(progressList), "既有报名进度查询不受后设分级影响");
    }

    // ---------- 夹具 ----------

    private HttpExchange call(String method, String template, String query, Map<String, String> pathVars,
                               String body, String asUser) throws Exception {
        return invoke(router, method, template, query, pathVars, body, asUser);
    }

    private HttpExchange invoke(LearnTestRouter target, String method, String template, String query,
                                 Map<String, String> pathVars, String body, String asUser) throws Exception {
        LearnTestRouter.Route route = target.route(method, template);
        assertNotNull(route, "路由必须注册: " + method + " " + template);
        LearnTestExchange exchange = new LearnTestExchange(method, template, query, pathVars, body);
        exchange.attr(LearnGuard.PRINCIPAL_ATTR,
                new Principal(asUser, asUser, Set.of(), Set.of(), "test-device"));
        route.handler().handle(exchange);
        return exchange;
    }

    private ApiException expectFailure(ErrorCode code, String method, String template, String query,
                                       Map<String, String> pathVars, String body, String asUser) throws Exception {
        LearnTestRouter.Route route = router.route(method, template);
        assertNotNull(route, "路由必须注册: " + method + " " + template);
        LearnTestExchange exchange = new LearnTestExchange(method, template, query, pathVars, body);
        exchange.attr(LearnGuard.PRINCIPAL_ATTR,
                new Principal(asUser, asUser, Set.of(), Set.of(), "test-device"));
        ApiException failure = assertThrows(ApiException.class, () -> route.handler().handle(exchange));
        assertEquals(code, failure.code());
        assertEquals(code.status(), failure.httpStatus());
        return failure;
    }

    private int status(HttpExchange exchange) {
        return ((LearnTestExchange.CapturedResponse) exchange.response()).status();
    }

    @SuppressWarnings("unchecked")
    private Set<String> itemIds(HttpExchange listCall) {
        Map<String, Object> body = (Map<String, Object>) ((LearnTestExchange.CapturedResponse) listCall.response()).body();
        assertEquals(Set.of("items", "limit", "offset"), body.keySet(), "分页信封键集（fe-fm：数据在 data 下）");
        return ((List<Map<String, Object>>) body.get("items")).stream()
                .map(item -> (String) item.get("id"))
                .collect(Collectors.toCollection(HashSet::new));
    }

    private String createCourse(String userId, String title, String visibility) throws Exception {
        HttpExchange created = call("POST", "/api/learn/courses", null, Map.of(),
                "{\"title\":\"" + title + "\",\"visibility\":\"" + visibility + "\"}", userId);
        assertEquals(200, status(created));
        return (String) ((Map<String, Object>) ((LearnTestExchange.CapturedResponse) created.response()).body()).get("id");
    }

    private String createChapter(String courseId, String userId, String title) throws Exception {
        HttpExchange created = call("POST", "/api/learn/courses/{id}/chapters", null, Map.of("id", courseId),
                "{\"title\":\"" + title + "\"}", userId);
        assertEquals(200, status(created));
        return (String) ((Map<String, Object>) ((LearnTestExchange.CapturedResponse) created.response()).body()).get("id");
    }

    private String createLesson(String chapterId, String userId, String title, String kind) throws Exception {
        HttpExchange created = call("POST", "/api/learn/chapters/{id}/lessons", null, Map.of("id", chapterId),
                "{\"title\":\"" + title + "\",\"kind\":\"" + kind + "\"}", userId);
        assertEquals(200, status(created));
        return (String) ((Map<String, Object>) ((LearnTestExchange.CapturedResponse) created.response()).body()).get("id");
    }

    private void seedMember(String courseId, String userId) {
        CourseMember member = new CourseMember();
        member.setId(UUID.randomUUID().toString());
        member.setCourseId(courseId);
        member.setUserId(userId);
        member.setRole("student");
        member.setStatus("active");
        member.setUpdatedAt(LocalDateTime.now());
        member.setRev(0);
        member.setDeletedAt(null);
        data.mapper(CourseMemberMapper.class).insert(member);
    }
}

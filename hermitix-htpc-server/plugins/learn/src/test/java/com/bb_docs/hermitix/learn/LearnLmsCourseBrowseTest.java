package com.bb_docs.hermitix.learn;

import com.bb_docs.hermitix.learn.mapper.CourseMemberMapper;
import com.bb_docs.hermitix.learn.mapper.EnrollmentMapper;
import com.bb_docs.hermitix.learn.mapper.LearnMappers;
import com.bb_docs.hermitix.learn.mapper.LessonProgressMapper;
import com.bb_docs.hermitix.learn.mapper.LmsMappers;
import com.bb_docs.hermitix.learn.model.CourseMember;
import com.bb_docs.hermitix.learn.model.Enrollment;
import com.bb_docs.hermitix.learn.model.LessonProgress;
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
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.UUID;
import java.util.stream.Collectors;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

/** LRN-01 课程库浏览（分类/标签/难度/搜索）H2 实证（实施批 2026-12-17）：V6 分类/标签/难度字段读写 +
 *  列表 category/tag/difficulty 过滤（AND 叠加既有 q/status）+ 分类+标签组合筛选（验收硬指标）+
 *  课程卡 totalLessons/progressPercent + 可见范围 owner∪member / LRN-20 适龄过滤不回归。
 *  夹具=LearnH2DataAccess（真实 Flyway+MODE=MySQL+生产 mapper XML），惯例同 LearnLmsCourseEndpointsTest。 */
class LearnLmsCourseBrowseTest {

    private static final String U1 = "u1";
    private static final String U2 = "u2";
    private static final String KID = "kid1";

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

    /** 种子目录 id 载体（seedCatalog 返回值；断言用真 id 而非占位符）。 */
    private record Catalog(String c1, String c2, String c3, String c4, String c5) {
    }

    // ---------- 字段读写（创建/更新/校验） ----------

    @Test
    @DisplayName("创建带分类/标签/难度：视图回显三字段；未设置一律 null/[]；详情同回显")
    @SuppressWarnings("unchecked")
    void createWithTaxonomyEchoesFields() throws Exception {
        HttpExchange created = call("POST", "/api/learn/courses", null, Map.of(),
                "{\"title\":\"Python 实战\",\"visibility\":\"family\",\"category\":\"编程\",\"tags\":[\"python\",\"项目\"],\"difficulty\":\"beginner\"}", U1);
        assertEquals(200, ((LearnTestExchange.CapturedResponse) created.response()).status());
        Map<String, Object> body = (Map<String, Object>) ((LearnTestExchange.CapturedResponse) created.response()).body();
        assertEquals("编程", body.get("category"));
        assertEquals(List.of("python", "项目"), body.get("tags"));
        assertEquals("beginner", body.get("difficulty"));

        HttpExchange detail = call("GET", "/api/learn/courses/{id}", null, Map.of("id", (String) body.get("id")), null, U1);
        Map<String, Object> detailBody = (Map<String, Object>) ((LearnTestExchange.CapturedResponse) detail.response()).body();
        assertEquals("编程", detailBody.get("category"), "详情视图同回显分类/标签/难度");
        assertEquals(List.of("python", "项目"), detailBody.get("tags"));
        assertEquals("beginner", detailBody.get("difficulty"));

        String plain = createCourse(U1, "无属性课", "family");
        HttpExchange plainDetail = call("GET", "/api/learn/courses/{id}", null, Map.of("id", plain), null, U1);
        Map<String, Object> plainBody = (Map<String, Object>) ((LearnTestExchange.CapturedResponse) plainDetail.response()).body();
        assertNull(plainBody.get("category"), "未设置分类 → null");
        assertEquals(List.of(), plainBody.get("tags"), "未设置标签 → 空数组（非 null）");
        assertNull(plainBody.get("difficulty"), "未设置难度 → null");
    }

    @Test
    @DisplayName("创建校验：difficulty 非法 422；tags 非数组 400/元素非字符串 400/元素空白 422/超 20 个 422；category 超 64 422/空白归 null+标签去重")
    @SuppressWarnings("unchecked")
    void createTaxonomyValidation() throws Exception {
        expectFailure(ErrorCode.VALIDATION, "POST", "/api/learn/courses", null, Map.of(),
                "{\"title\":\"x\",\"visibility\":\"family\",\"difficulty\":\"expert\"}", U1);
        expectFailure(ErrorCode.BAD_REQUEST, "POST", "/api/learn/courses", null, Map.of(),
                "{\"title\":\"x\",\"visibility\":\"family\",\"tags\":\"python\"}", U1);
        expectFailure(ErrorCode.BAD_REQUEST, "POST", "/api/learn/courses", null, Map.of(),
                "{\"title\":\"x\",\"visibility\":\"family\",\"tags\":[1]}", U1);
        expectFailure(ErrorCode.VALIDATION, "POST", "/api/learn/courses", null, Map.of(),
                "{\"title\":\"x\",\"visibility\":\"family\",\"tags\":[\" \"]}", U1);
        expectFailure(ErrorCode.VALIDATION, "POST", "/api/learn/courses", null, Map.of(),
                "{\"title\":\"x\",\"visibility\":\"family\",\"tags\":[\"a\",\"b\",\"c\",\"d\",\"e\",\"f\",\"g\",\"h\",\"i\",\"j\",\"k\",\"l\",\"m\",\"n\",\"o\",\"p\",\"q\",\"r\",\"s\",\"t\",\"u\"]}", U1);
        expectFailure(ErrorCode.VALIDATION, "POST", "/api/learn/courses", null, Map.of(),
                "{\"title\":\"x\",\"visibility\":\"family\",\"category\":\"" + "x".repeat(65) + "\"}", U1);
        // 分类空白 → 归 null（不报错）；重复标签写入去重保序
        HttpExchange dedup = call("POST", "/api/learn/courses", null, Map.of(),
                "{\"title\":\"x\",\"visibility\":\"family\",\"category\":\"  \",\"tags\":[\"a\",\"a\",\" b \"]}", U1);
        assertEquals(200, ((LearnTestExchange.CapturedResponse) dedup.response()).status());
        Map<String, Object> dedupBody = (Map<String, Object>) ((LearnTestExchange.CapturedResponse) dedup.response()).body();
        assertNull(dedupBody.get("category"), "分类空白归 null");
        assertEquals(List.of("a", "b"), dedupBody.get("tags"), "标签 trim+去重保序");
    }

    @Test
    @DisplayName("更新部分语义：清空分类（显式 null）/换标签/改难度；rev 锁仍生效；非法难度 422")
    @SuppressWarnings("unchecked")
    void updateTaxonomyPartialSemantics() throws Exception {
        HttpExchange seeded = call("POST", "/api/learn/courses", null, Map.of(),
                "{\"title\":\"种子\",\"visibility\":\"family\",\"category\":\"编程\",\"tags\":[\"python\"],\"difficulty\":\"beginner\"}", U1);
        assertEquals(200, ((LearnTestExchange.CapturedResponse) seeded.response()).status());
        String seededId = (String) ((Map<String, Object>) ((LearnTestExchange.CapturedResponse) seeded.response()).body()).get("id");
        HttpExchange updated = call("PUT", "/api/learn/courses/{id}", null, Map.of("id", seededId),
                "{\"category\":null,\"tags\":[\"scratch\"],\"difficulty\":\"advanced\",\"rev\":0}", U1);
        assertEquals(200, ((LearnTestExchange.CapturedResponse) updated.response()).status());
        Map<String, Object> body = (Map<String, Object>) ((LearnTestExchange.CapturedResponse) updated.response()).body();
        assertNull(body.get("category"), "显式 null 清空分类");
        assertEquals(List.of("scratch"), body.get("tags"));
        assertEquals("advanced", body.get("difficulty"));
        assertEquals(1, body.get("rev"));
        expectFailure(ErrorCode.VALIDATION, "PUT", "/api/learn/courses/{id}", null, Map.of("id", seededId),
                "{\"difficulty\":\"master\",\"rev\":1}", U1);
        expectFailure(ErrorCode.CONFLICT, "PUT", "/api/learn/courses/{id}", null, Map.of("id", seededId),
                "{\"category\":\"数学\",\"rev\":0}", U1);
        // 未带 category/tags/difficulty 的更新不动三字段（部分更新语义）
        HttpExchange titleOnly = call("PUT", "/api/learn/courses/{id}", null, Map.of("id", seededId),
                "{\"title\":\"只改标题\",\"rev\":1}", U1);
        Map<String, Object> titleBody = (Map<String, Object>) ((LearnTestExchange.CapturedResponse) titleOnly.response()).body();
        assertEquals("只改标题", titleBody.get("title"));
        assertEquals(List.of("scratch"), titleBody.get("tags"), "未带 tags 不改动");
        assertEquals("advanced", titleBody.get("difficulty"), "未带 difficulty 不改动");
    }

    // ---------- 列表过滤（单选/组合/AND 叠加） ----------

    @Test
    @DisplayName("列表过滤：category/tag/difficulty 单选命中与未命中；大小写不敏感；空白参=忽略")
    void listSingleTaxonomyFilters() throws Exception {
        Catalog catalog = seedCatalog();
        assertEquals(Set.of(catalog.c1(), catalog.c2(), catalog.c4()), listIds(U1, "category=编程"));
        assertEquals(Set.of(catalog.c3()), listIds(U1, "category=数学"));
        assertEquals(Set.of(catalog.c1(), catalog.c3(), catalog.c4()), listIds(U1, "tag=python"));
        assertEquals(Set.of(catalog.c1(), catalog.c3(), catalog.c4()), listIds(U1, "tag=PYTHON"), "标签大小写不敏感");
        assertEquals(Set.of(), listIds(U1, "tag=sql"), "未挂载标签 → 空");
        assertEquals(Set.of(catalog.c1(), catalog.c4()), listIds(U1, "difficulty=beginner"));
        assertEquals(Set.of(catalog.c2()), listIds(U1, "difficulty=advanced"));
        assertEquals(Set.of(), listIds(U1, "category=体育"), "无该分类 → 空");
        assertEquals(5, listIds(U1, null).size(), "无过滤参 → 全量（含无属性课 c5）");
        assertEquals(5, listIds(U1, "category=").size(), "空白参=不过滤（忽略）");
        assertTrue(listIds(U1, null).contains(catalog.c5()), "无属性课无过滤参时可见");
    }

    @Test
    @DisplayName("分类+标签组合筛选（LRN-01 验收硬指标）：AND 命中/未命中；与 q/status/difficulty 叠加")
    void listCombinedTaxonomyFilters() throws Exception {
        Catalog catalog = seedCatalog();
        // 分类+标签组合：编程∩python = c1+c4；数学∩python = c3；编程∩scratch = c2；数学∩scratch = 空
        assertEquals(Set.of(catalog.c1(), catalog.c4()), listIds(U1, "category=编程&tag=python"));
        assertEquals(Set.of(catalog.c3()), listIds(U1, "category=数学&tag=python"));
        assertEquals(Set.of(catalog.c2()), listIds(U1, "category=编程&tag=scratch"));
        assertEquals(Set.of(), listIds(U1, "category=数学&tag=scratch"), "组合未命中 → 空");
        // 三路叠加：分类+标签+难度
        assertEquals(Set.of(catalog.c1(), catalog.c4()), listIds(U1, "category=编程&tag=python&difficulty=beginner"));
        assertEquals(Set.of(), listIds(U1, "category=编程&tag=python&difficulty=advanced"));
        // 与既有 q/status AND 叠加（q 命中 title 子串；c4 已发布）
        assertEquals(Set.of(catalog.c1()), listIds(U1, "category=编程&q=实战"));
        assertEquals(Set.of(catalog.c4()), listIds(U1, "category=编程&status=published"));
        assertEquals(Set.of(catalog.c1(), catalog.c2()), listIds(U1, "category=编程&status=draft"));
        expectFailure(ErrorCode.VALIDATION, "GET", "/api/learn/courses", "difficulty=expert", Map.of(), null, U1);
    }

    @Test
    @DisplayName("课程卡口径：totalLessons/completedLessons/progressPercent（报名+1/2 课时完成=50%）")
    @SuppressWarnings("unchecked")
    void courseCardLessonCountsAndProgress() throws Exception {
        HttpExchange created = call("POST", "/api/learn/courses", null, Map.of(),
                "{\"title\":\"进度课\",\"visibility\":\"family\",\"category\":\"编程\"}", U1);
        String courseId = (String) ((Map<String, Object>) ((LearnTestExchange.CapturedResponse) created.response()).body()).get("id");
        String chapterId = createChapter(courseId, U1, "第一章");
        String lessonA = createLesson(chapterId, U1, "课时A", "reading");
        createLesson(chapterId, U1, "课时B", "reading");
        // 报名 + 课时A 完成（seed 直插：进度端点属 LmsEnrollmentEndpoints 已另测）
        Enrollment enrollment = new Enrollment();
        enrollment.setId(UUID.randomUUID().toString());
        enrollment.setCourseId(courseId);
        enrollment.setUserId(U1);
        enrollment.setStatus("active");
        enrollment.setEnrolledAt(LocalDateTime.now());
        enrollment.setUpdatedAt(LocalDateTime.now());
        enrollment.setRev(0);
        enrollment.setDeletedAt(null);
        data.mapper(EnrollmentMapper.class).insert(enrollment);
        LessonProgress progress = new LessonProgress();
        progress.setId(UUID.randomUUID().toString());
        progress.setEnrollmentId(enrollment.getId());
        progress.setLessonId(lessonA);
        progress.setStatus("completed");
        progress.setProgressPercent(100);
        progress.setUpdatedAt(LocalDateTime.now());
        progress.setRev(0);
        progress.setDeletedAt(null);
        data.mapper(LessonProgressMapper.class).insert(progress);

        List<Object> items = listItems(U1, "category=编程");
        assertEquals(1, items.size(), "分类筛选命中带进度课程");
        Map<String, Object> card = (Map<String, Object>) items.get(0);
        assertEquals(courseId, card.get("id"));
        assertEquals(2, card.get("totalLessons"), "课程卡：总课时=alive 课时数");
        assertEquals(1, card.get("completedLessons"));
        assertEquals(50, card.get("progressPercent"), "课程卡：完成百分比=50%");
        assertEquals("编程", card.get("category"), "课程卡回显分类");
        assertEquals(List.of(), card.get("tags"));
    }

    // ---------- 可见范围与适龄过滤不回归 ----------

    @Test
    @DisplayName("可见范围不回归：成员课程按分类可见；removed 成员零可见（G16 口径列表为空）")
    void taxonomyFilterPreservesVisibilityScope() throws Exception {
        HttpExchange created = call("POST", "/api/learn/courses", null, Map.of(),
                "{\"title\":\"共享编程课\",\"visibility\":\"shared\",\"category\":\"编程\"}", U1);
        String courseId = (String) ((Map<String, Object>) ((LearnTestExchange.CapturedResponse) created.response()).body()).get("id");
        seedMember(courseId, U2, "student", "active");
        assertEquals(Set.of(courseId), listIds(U2, "category=编程"), "active 成员按分类可见");
        assertEquals(Set.of(), listIds(U2, "category=数学"), "成员分类未命中 → 空");
        seedMember(courseId, "u3", "student", "active");
        replaceMemberStatus(courseId, "u3", "removed");
        assertEquals(Set.of(), listIds("u3", "category=编程"), "removed 成员零可见（可见范围不回归）");
    }

    @Test
    @DisplayName("LRN-20 适龄过滤不回归：kid cap=1 时分类筛选与越级过滤 AND 叠加（越级课程不出现）")
    void taxonomyFilterComposesWithKidAgeFilter() throws Exception {
        governance.managedChild(KID, 1);
        HttpExchange low = call("POST", "/api/learn/courses", null, Map.of(),
                "{\"title\":\"低分级编程课\",\"visibility\":\"family\",\"category\":\"编程\"}", U1);
        String lowId = (String) ((Map<String, Object>) ((LearnTestExchange.CapturedResponse) low.response()).body()).get("id");
        HttpExchange high = call("POST", "/api/learn/courses", null, Map.of(),
                "{\"title\":\"高分级编程课\",\"visibility\":\"family\",\"category\":\"编程\"}", U1);
        String highId = (String) ((Map<String, Object>) ((LearnTestExchange.CapturedResponse) high.response()).body()).get("id");
        governance.rating("learn", lowId, 1);
        governance.rating("learn", highId, 2); // cap=1 → 越级
        seedMember(lowId, KID, "student", "active");
        seedMember(highId, KID, "student", "active");
        assertEquals(Set.of(lowId), listIds(KID, "category=编程"), "kid 分类筛选仍受适龄过滤（AND 叠加）");
        assertEquals(Set.of(lowId), listIds(KID, null), "kid 无过滤参基线（越级课程不出现）");
    }

    // ---------- 夹具 ----------

    /** 种子目录：c1-c4 带分类/标签/难度（c4 已发布），c5 无任何分类属性。 */
    private Catalog seedCatalog() throws Exception {
        String c1 = createCourseWith(U1, "Python 项目实战", "编程", "[\"python\",\"项目\"]", "beginner");
        String c2 = createCourseWith(U1, "Scratch 启蒙", "编程", "[\"scratch\"]", "advanced");
        String c3 = createCourseWith(U1, "数学思维训练", "数学", "[\"python\",\"思维\"]", "intermediate");
        String c4 = createCourseWith(U1, "Python 基础", "编程", "[\"python\"]", "beginner");
        String c5 = createCourse(U1, "无属性课", "family");
        // c4 走完整发布链（publish 前置校验：章节/课时/资源）
        String chapterId = createChapter(c4, U1, "第一章");
        String lessonId = createLesson(chapterId, U1, "视频课时", "video");
        createResource(lessonId, U1, "media", "media:item-1");
        assertEquals(200, ((LearnTestExchange.CapturedResponse) call("POST", "/api/learn/courses/{id}/publish", null,
                Map.of("id", c4), null, U1).response()).status());
        return new Catalog(c1, c2, c3, c4, c5);
    }

    private String createCourseWith(String userId, String title, String category, String tagsJson, String difficulty) throws Exception {
        HttpExchange created = call("POST", "/api/learn/courses", null, Map.of(),
                "{\"title\":\"" + title + "\",\"visibility\":\"family\",\"category\":\"" + category + "\",\"tags\":" + tagsJson +
                ",\"difficulty\":\"" + difficulty + "\"}", userId);
        assertEquals(200, ((LearnTestExchange.CapturedResponse) created.response()).status());
        return (String) ((Map<String, Object>) ((LearnTestExchange.CapturedResponse) created.response()).body()).get("id");
    }

    private List<Object> listItems(String userId, String query) throws Exception {
        HttpExchange list = call("GET", "/api/learn/courses", query, Map.of(), null, userId);
        assertEquals(200, ((LearnTestExchange.CapturedResponse) list.response()).status());
        return (List<Object>) ((Map<String, Object>) ((LearnTestExchange.CapturedResponse) list.response()).body()).get("items");
    }

    private Set<String> listIds(String userId, String query) throws Exception {
        return listItems(userId, query).stream()
                .map(x -> (String) ((Map<String, Object>) x).get("id"))
                .collect(Collectors.toSet());
    }

    private HttpExchange call(String method, String template, String query, Map<String, String> pathVars,
                              String body, String asUser) throws Exception {
        LearnTestRouter.Route route = router.route(method, template);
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

    private String createCourse(String userId, String title, String visibility) throws Exception {
        HttpExchange created = call("POST", "/api/learn/courses", null, Map.of(),
                "{\"title\":\"" + title + "\",\"visibility\":\"" + visibility + "\"}", userId);
        assertEquals(200, ((LearnTestExchange.CapturedResponse) created.response()).status());
        return (String) ((Map<String, Object>) ((LearnTestExchange.CapturedResponse) created.response()).body()).get("id");
    }

    private String createChapter(String courseId, String userId, String title) throws Exception {
        HttpExchange created = call("POST", "/api/learn/courses/{id}/chapters", null, Map.of("id", courseId),
                "{\"title\":\"" + title + "\"}", userId);
        assertEquals(200, ((LearnTestExchange.CapturedResponse) created.response()).status());
        return (String) ((Map<String, Object>) ((LearnTestExchange.CapturedResponse) created.response()).body()).get("id");
    }

    private String createLesson(String chapterId, String userId, String title, String kind) throws Exception {
        HttpExchange created = call("POST", "/api/learn/chapters/{id}/lessons", null, Map.of("id", chapterId),
                "{\"title\":\"" + title + "\",\"kind\":\"" + kind + "\"}", userId);
        assertEquals(200, ((LearnTestExchange.CapturedResponse) created.response()).status());
        return (String) ((Map<String, Object>) ((LearnTestExchange.CapturedResponse) created.response()).body()).get("id");
    }

    private String createResource(String lessonId, String userId, String domain, String ref) throws Exception {
        HttpExchange created = call("POST", "/api/learn/lessons/{id}/resources", null, Map.of("id", lessonId),
                "{\"resourceDomain\":\"" + domain + "\",\"resourceRef\":\"" + ref + "\"}", userId);
        assertEquals(200, ((LearnTestExchange.CapturedResponse) created.response()).status());
        return (String) ((Map<String, Object>) ((LearnTestExchange.CapturedResponse) created.response()).body()).get("id");
    }

    private void seedMember(String courseId, String userId, String role, String status) {
        CourseMember member = new CourseMember();
        member.setId(UUID.randomUUID().toString());
        member.setCourseId(courseId);
        member.setUserId(userId);
        member.setRole(role);
        member.setStatus(status);
        member.setUpdatedAt(LocalDateTime.now());
        member.setRev(0);
        member.setDeletedAt(null);
        data.mapper(CourseMemberMapper.class).insert(member);
    }

    private void replaceMemberStatus(String courseId, String userId, String status) {
        CourseMember member = data.mapper(CourseMemberMapper.class).findByCourseAndUser(courseId, userId);
        member.setStatus(status);
        member.setRev(member.getRev() + 1);
        member.setUpdatedAt(LocalDateTime.now());
        data.mapper(CourseMemberMapper.class).update(member);
    }
}

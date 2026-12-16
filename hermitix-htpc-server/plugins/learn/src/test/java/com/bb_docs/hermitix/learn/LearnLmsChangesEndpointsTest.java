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

import java.net.URLEncoder;
import java.nio.charset.StandardCharsets;
import java.time.LocalDateTime;
import java.time.OffsetDateTime;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.UUID;
import java.util.regex.Pattern;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * B-16 LRN-19 增量同步 feed H2 实证（GET /api/learn/changes）：全量快照信封口径 + since 增量 + tombstone（含删课时级联资源）
 * + 可见性隔离（G16 不可见=不存在）+ 本人进度隔离 + cursor 幂等轮询 + since 非法 400。
 * 夹具=LearnH2DataAccess（真实 Flyway+MODE=MySQL+生产 mapper XML），惯例同 LearnLmsCourseEndpointsTest。
 */
class LearnLmsChangesEndpointsTest {

    private static final String U1 = "u1";
    private static final String U2 = "u2";
    private static final String U3 = "u3";
    private static final Pattern RFC3339 = Pattern.compile("\\d{4}-\\d{2}-\\d{2}T\\d{2}:\\d{2}:\\d{2}(\\.\\d+)?[+-]\\d{2}:\\d{2}");
    /** 远过去时间：全量口径下「一切皆增量」（since 严格大于）。 */
    private static final String EPOCH = "2020-01-01T00:00:00Z";

    private LearnH2DataAccess data;
    private LearnTestRouter router;

    @BeforeEach
    void setUp() {
        data = LearnH2DataAccess.start();
        data.migrate(List.of(LearnH2DataAccess.MIGRATION_LOCATION), LearnH2DataAccess.HISTORY_TABLE);
        data.registerMappers(LearnMappers.all());
        data.registerMappers(LmsMappers.all());
        router = new LearnTestRouter();
        LearnEndpoints.Ctx ctx = new LearnEndpoints.Ctx(data, new LearnTestAuthService(), null);
        // 生产注册顺序子集（changes 依赖课程/报名端点建夹具）
        LmsCourseEndpoints.register(router, ctx);
        LmsEnrollmentEndpoints.register(router, ctx);
        LmsChangesEndpoints.register(router, ctx);
        LearnEndpoints.register(router, ctx);
    }

    @AfterEach
    void tearDown() {
        if (data != null) {
            data.close();
        }
    }

    // ---------- 全量快照 ----------

    @Test
    @DisplayName("全量快照：since 省略 → 结构四族+进度全量 + cursor RFC3339 + 信封 data 口径（body=数据对象本身）")
    @SuppressWarnings("unchecked")
    void fullSnapshotEnvelope() throws Exception {
        String courseId = createCourse(U1, "快照课程", "family");
        String chapterId = createChapter(courseId, U1, "第一章");
        String lessonId = createLesson(chapterId, U1, "第一课时", "reading");
        String resourceId = createResource(lessonId, U1, "media", "media-object-1");

        HttpExchange resp = call("GET", "/api/learn/changes", null, Map.of(), null, U1);
        assertEquals(200, status(resp));
        Map<String, Object> body = bodyOf(resp);
        assertEquals(null, body.get("since"), "since 省略 → 回显 null（全量口径）");
        assertTrue(RFC3339.matcher((String) body.get("cursor")).matches(), "cursor 必须 RFC3339 带时区: " + body.get("cursor"));
        assertEquals(1, ((List<Object>) body.get("courses")).size());
        assertEquals(courseId, ((Map<String, Object>) ((List<Object>) body.get("courses")).get(0)).get("id"));
        assertEquals(chapterId, ((Map<String, Object>) ((List<Object>) body.get("chapters")).get(0)).get("id"));
        assertEquals(lessonId, ((Map<String, Object>) ((List<Object>) body.get("lessons")).get(0)).get("id"));
        assertEquals(resourceId, ((Map<String, Object>) ((List<Object>) body.get("resources")).get(0)).get("id"));
        assertEquals(List.of(), body.get("progress"), "无报名 → progress 空");
        Map<String, Object> deleted = (Map<String, Object>) body.get("deleted");
        for (String key : List.of("courses", "chapters", "lessons", "resources")) {
            assertEquals(List.of(), deleted.get(key), "无删除 → deleted." + key + " 空");
        }
    }

    @Test
    @DisplayName("路由注册完整性：GET /api/learn/changes 已注册")
    void changesRouteRegistered() {
        assertNotNull(router.route("GET", "/api/learn/changes"), "路由必须注册: GET /api/learn/changes");
    }

    // ---------- 增量 ----------

    @Test
    @DisplayName("增量：since=前次 cursor → 仅返回变化课时（PUT rev 更新），其余族为空")
    @SuppressWarnings("unchecked")
    void incrementalDelta() throws Exception {
        String courseId = createCourse(U1, "增量课程", "family");
        String chapterId = createChapter(courseId, U1, "第一章");
        String lessonId = createLesson(chapterId, U1, "第一课时", "reading");
        // cursor 重叠窗=−1s：夹具须先于重叠窗落定，否则新建实体被增量批重投（重复投递优于丢失的设计内行为）
        Thread.sleep(2000);

        Map<String, Object> first = bodyOf(call("GET", "/api/learn/changes", null, Map.of(), null, U1));
        String cursor1 = (String) first.get("cursor");

        HttpExchange updated = call("PUT", "/api/learn/lessons/{id}", null, Map.of("id", lessonId),
                "{\"title\":\"第一课时（改）\",\"rev\":0}", U1);
        assertEquals(200, status(updated));

        HttpExchange delta = call("GET", "/api/learn/changes", sinceQuery(cursor1), Map.of(), null, U1);
        assertEquals(200, status(delta));
        Map<String, Object> body = bodyOf(delta);
        assertEquals(0, ((List<Object>) body.get("courses")).size(), "课程未变 → courses 空");
        assertEquals(0, ((List<Object>) body.get("chapters")).size(), "章节未变 → chapters 空");
        List<Object> lessons = (List<Object>) body.get("lessons");
        assertEquals(1, lessons.size(), "仅变化课时入 feed");
        Map<String, Object> lesson = (Map<String, Object>) lessons.get(0);
        assertEquals(lessonId, lesson.get("id"));
        assertEquals("第一课时（改）", lesson.get("title"));
        assertEquals(1, lesson.get("rev"), "rev 随写递增（对账）");
        assertEquals(0, ((List<Object>) body.get("resources")).size());
        assertEquals(0, ((List<Object>) body.get("progress")).size());
    }

    @Test
    @DisplayName("空变更轮询：since=未来 → 全空 + cursor 仍推进；幂等再轮询仍全空")
    @SuppressWarnings("unchecked")
    void emptyPollAdvancesCursor() throws Exception {
        String future = OffsetDateTime.now().plusHours(1).withOffsetSameLocal(java.time.ZoneOffset.UTC).toString();
        HttpExchange resp = call("GET", "/api/learn/changes", sinceQuery(future), Map.of(), null, U1);
        assertEquals(200, status(resp));
        Map<String, Object> body = bodyOf(resp);
        assertEquals(0, ((List<Object>) body.get("courses")).size());
        assertEquals(0, ((List<Object>) body.get("lessons")).size());
        assertEquals(0, ((List<Object>) body.get("progress")).size());
        assertNotNull(body.get("cursor"));
        HttpExchange again = call("GET", "/api/learn/changes", sinceQuery((String) body.get("cursor")), Map.of(), null, U1);
        assertEquals(200, status(again));
        Map<String, Object> body2 = bodyOf(again);
        assertEquals(0, ((List<Object>) body2.get("courses")).size(), "无变更 → 幂等空批");
    }

    // ---------- tombstone ----------

    @Test
    @DisplayName("tombstone：删课程 → deleted.courses 带 id+deletedAt；courses 不再出现该课程")
    @SuppressWarnings("unchecked")
    void courseTombstone() throws Exception {
        String courseId = createCourse(U1, "待删课程", "family");
        Map<String, Object> first = bodyOf(call("GET", "/api/learn/changes", null, Map.of(), null, U1));
        String cursor1 = (String) first.get("cursor");

        HttpExchange deleted = call("DELETE", "/api/learn/courses/{id}", null, Map.of("id", courseId), null, U1);
        assertTrue(((LearnTestExchange.CapturedResponse) deleted.response()).isNoContent());

        HttpExchange poll = call("GET", "/api/learn/changes", sinceQuery(cursor1), Map.of(), null, U1);
        Map<String, Object> body = bodyOf(poll);
        assertEquals(0, ((List<Object>) body.get("courses")).size(), "软删课程不入视图");
        List<Object> deletedCourses = (List<Object>) ((Map<String, Object>) body.get("deleted")).get("courses");
        assertEquals(1, deletedCourses.size());
        Map<String, Object> tomb = (Map<String, Object>) deletedCourses.get(0);
        assertEquals(courseId, tomb.get("id"));
        assertTrue(RFC3339.matcher((String) tomb.get("deletedAt")).matches(), "deletedAt 必须 RFC3339: " + tomb.get("deletedAt"));
    }

    @Test
    @DisplayName("tombstone 级联：删课时 → deleted.lessons+deleted.resources 同批（与 deleteLesson 级联软删同源）")
    @SuppressWarnings("unchecked")
    void lessonDeleteCascadesResourceTombstone() throws Exception {
        String courseId = createCourse(U1, "级联课程", "family");
        String chapterId = createChapter(courseId, U1, "第一章");
        String lessonId = createLesson(chapterId, U1, "第一课时", "reading");
        String resourceId = createResource(lessonId, U1, "media", "media-object-1");
        Map<String, Object> first = bodyOf(call("GET", "/api/learn/changes", null, Map.of(), null, U1));
        String cursor1 = (String) first.get("cursor");

        HttpExchange deleted = call("DELETE", "/api/learn/lessons/{id}", null, Map.of("id", lessonId), null, U1);
        assertTrue(((LearnTestExchange.CapturedResponse) deleted.response()).isNoContent());

        HttpExchange poll = call("GET", "/api/learn/changes", sinceQuery(cursor1), Map.of(), null, U1);
        Map<String, Object> body = bodyOf(poll);
        assertEquals(0, ((List<Object>) body.get("lessons")).size());
        assertEquals(0, ((List<Object>) body.get("resources")).size());
        Map<String, Object> deletedMap = (Map<String, Object>) body.get("deleted");
        List<Object> deletedLessons = (List<Object>) deletedMap.get("lessons");
        List<Object> deletedResources = (List<Object>) deletedMap.get("resources");
        assertEquals(1, deletedLessons.size());
        assertEquals(lessonId, ((Map<String, Object>) deletedLessons.get(0)).get("id"));
        assertEquals(1, deletedResources.size());
        assertEquals(resourceId, ((Map<String, Object>) deletedResources.get(0)).get("id"));
    }

    // ---------- 可见性（G16） ----------

    @Test
    @DisplayName("可见性：owner 与 active 成员可见；无关用户全空（不可见=不存在，不泄露）")
    @SuppressWarnings("unchecked")
    void visibilityIsolation() throws Exception {
        String courseId = createCourse(U1, "隔离课程", "private");
        createChapter(courseId, U1, "第一章");
        seedMember(courseId, U3, "student", "active");

        HttpExchange owner = call("GET", "/api/learn/changes", null, Map.of(), null, U1);
        assertEquals(1, ((List<Object>) bodyOf(owner).get("courses")).size());
        HttpExchange member = call("GET", "/api/learn/changes", null, Map.of(), null, U3);
        assertEquals(1, ((List<Object>) bodyOf(member).get("courses")).size(),
                "active 成员可见 owner 课程（与 listCourses 同源）");
        HttpExchange stranger = call("GET", "/api/learn/changes", null, Map.of(), null, U2);
        Map<String, Object> body = bodyOf(stranger);
        for (String key : List.of("courses", "chapters", "lessons", "resources", "progress")) {
            assertEquals(List.of(), body.get(key), "无关用户 " + key + " 必须全空");
        }
    }

    // ---------- 进度 ----------

    @Test
    @DisplayName("进度增量：本人 PUT progress → feed 带 progress 行；他人进度隔离")
    @SuppressWarnings("unchecked")
    void progressDeltaAndIsolation() throws Exception {
        String courseId = createCourse(U1, "进度课程", "family");
        String chapterId = createChapter(courseId, U1, "第一章");
        String lessonId = createLesson(chapterId, U1, "第一课时", "reading");
        assertEquals(200, status(call("POST", "/api/learn/courses/{id}/enroll", null, Map.of("id", courseId), null, U1)));
        HttpExchange graded = call("PUT", "/api/learn/lessons/{id}/progress", null, Map.of("id", lessonId),
                "{\"status\":\"completed\"}", U1);
        assertEquals(200, status(graded));

        HttpExchange mine = call("GET", "/api/learn/changes", sinceQuery(EPOCH), Map.of(), null, U1);
        List<Object> progress = (List<Object>) bodyOf(mine).get("progress");
        assertEquals(1, progress.size(), "本人进度入 feed");
        Map<String, Object> row = (Map<String, Object>) progress.get(0);
        assertEquals(lessonId, row.get("lessonId"));
        assertEquals("completed", row.get("status"));

        String otherCourse = createCourse(U2, "他人课程", "family");
        String otherChapter = createChapter(otherCourse, U2, "第一章");
        String otherLesson = createLesson(otherChapter, U2, "他人课时", "reading");
        assertEquals(200, status(call("POST", "/api/learn/courses/{id}/enroll", null, Map.of("id", otherCourse), null, U2)));
        assertEquals(200, status(call("PUT", "/api/learn/lessons/{id}/progress", null, Map.of("id", otherLesson),
                "{\"status\":\"in_progress\",\"progressPercent\":40}", U2)));

        HttpExchange other = call("GET", "/api/learn/changes", sinceQuery(EPOCH), Map.of(), null, U2);
        List<Object> otherProgress = (List<Object>) bodyOf(other).get("progress");
        assertEquals(1, otherProgress.size(), "U2 仅见本人进度");
        assertEquals(otherLesson, ((Map<String, Object>) otherProgress.get(0)).get("lessonId"));
        List<Object> otherCourses = (List<Object>) bodyOf(other).get("courses");
        assertEquals(1, otherCourses.size(), "U2 见自有课程，不见 U1 课程");
        assertEquals(otherCourse, ((Map<String, Object>) otherCourses.get(0)).get("id"));
    }

    // ---------- 入参校验 ----------

    @Test
    @DisplayName("since 非法 → 400（含无时区形态：G12 新端点 RFC3339 必须带时区）")
    void invalidSinceRejected() throws Exception {
        expectFailure(ErrorCode.BAD_REQUEST, "GET", "/api/learn/changes", "since=not-a-date", Map.of(), null, U1);
        expectFailure(ErrorCode.BAD_REQUEST, "GET", "/api/learn/changes", "since=2026-12-16T20:00:00", Map.of(), null, U1);
    }

    // ---------- 夹具 ----------

    /** since 查询参：RFC3339 的 '+' 须编码 %2B（queryParams 解码口径同 HttpRequest.decode 注释）。 */
    private static String sinceQuery(String rfc3339) {
        return "since=" + URLEncoder.encode(rfc3339, StandardCharsets.UTF_8);
    }

    private static int status(HttpExchange exchange) {
        return ((LearnTestExchange.CapturedResponse) exchange.response()).status();
    }

    @SuppressWarnings("unchecked")
    private static Map<String, Object> bodyOf(HttpExchange exchange) {
        return (Map<String, Object>) ((LearnTestExchange.CapturedResponse) exchange.response()).body();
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
        assertEquals(200, status(created));
        return (String) bodyOf(created).get("id");
    }

    private String createChapter(String courseId, String userId, String title) throws Exception {
        HttpExchange created = call("POST", "/api/learn/courses/{id}/chapters", null, Map.of("id", courseId),
                "{\"title\":\"" + title + "\"}", userId);
        assertEquals(200, status(created));
        return (String) bodyOf(created).get("id");
    }

    private String createLesson(String chapterId, String userId, String title, String kind) throws Exception {
        HttpExchange created = call("POST", "/api/learn/chapters/{id}/lessons", null, Map.of("id", chapterId),
                "{\"title\":\"" + title + "\",\"kind\":\"" + kind + "\"}", userId);
        assertEquals(200, status(created));
        return (String) bodyOf(created).get("id");
    }

    private String createResource(String lessonId, String userId, String domain, String ref) throws Exception {
        HttpExchange created = call("POST", "/api/learn/lessons/{id}/resources", null, Map.of("id", lessonId),
                "{\"resourceDomain\":\"" + domain + "\",\"resourceRef\":\"" + ref + "\"}", userId);
        assertEquals(200, status(created));
        return (String) bodyOf(created).get("id");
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
}

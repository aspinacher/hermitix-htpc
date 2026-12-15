package com.bb_docs.hermitix.learn;

import com.bb_docs.hermitix.learn.mapper.EnrollmentMapper;
import com.bb_docs.hermitix.learn.mapper.LessonProgressMapper;
import com.bb_docs.hermitix.learn.mapper.LearnMappers;
import com.bb_docs.hermitix.learn.mapper.LmsMappers;
import com.bb_docs.hermitix.learn.service.LearnGuard;
import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import com.bb_docs.hermitix.server.api.http.HttpExchange;
import com.bb_docs.hermitix.server.api.security.Principal;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.regex.Pattern;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

/** G6 LMS · B2 报名/进度组端点 H2 实证（分册1 §6 B2 口径）：enroll 幂等 uk+private 仅 owner+归档 409、
 * enrollments 列表口径（本人/owner/teacher）、completed 服务端校验 422 missing[]、progress upsert（uk 幂等+三态）、
 * 未报名 404、进度查询口径。夹具惯例同 LearnDeckShareTest。 */
class LearnLmsEnrollmentEndpointsTest {

    private static final String U1 = "u1";
    private static final String U2 = "u2";
    private static final String U3 = "u3";
    private static final Pattern RFC3339 = Pattern.compile("\\d{4}-\\d{2}-\\d{2}T\\d{2}:\\d{2}:\\d{2}(\\.\\d+)?[+-]\\d{2}:\\d{2}");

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
        LearnDeckShareEndpoints.register(router, ctx);
        LearnDeckTransferEndpoints.register(router, ctx);
        LmsCourseEndpoints.register(router, ctx);
        LmsEnrollmentEndpoints.register(router, ctx);
        LearnEndpoints.register(router, ctx);
    }

    @AfterEach
    void tearDown() {
        if (data != null) {
            data.close();
        }
    }

    // ---------- enroll ----------

    @Test
    @DisplayName("enroll 幂等 uk：重复报名 200 同 id 仅一行；family 学生可报；视图 camelCase+RFC3339")
    @SuppressWarnings("unchecked")
    void enrollIdempotentAndFamilyOpen() throws Exception {
        String courseId = publishedFamilyCourse("家庭共修课");

        HttpExchange first = call("POST", "/api/learn/courses/{id}/enroll", null, Map.of("id", courseId), null, U2);
        assertEquals(200, ((LearnTestExchange.CapturedResponse) first.response()).status());
        Map<String, Object> body = (Map<String, Object>) ((LearnTestExchange.CapturedResponse) first.response()).body();
        assertEquals("active", body.get("status"));
        assertEquals(courseId, body.get("courseId"));
        assertEquals(U2, body.get("userId"));
        assertNotNull(body.get("enrolledAt"));
        assertTrue(RFC3339.matcher((String) body.get("enrolledAt")).matches(), "enrolledAt 必须 RFC3339 带时区");
        String enrollmentId = (String) body.get("id");

        HttpExchange again = call("POST", "/api/learn/courses/{id}/enroll", null, Map.of("id", courseId), null, U2);
        assertEquals(200, ((LearnTestExchange.CapturedResponse) again.response()).status());
        assertEquals(enrollmentId, ((Map<String, Object>) ((LearnTestExchange.CapturedResponse) again.response()).body()).get("id"),
                "幂等：重复报名必须同 id（uk course_id+user_id）");
        assertNotNull(data.mapper(EnrollmentMapper.class).findByCourseAndUser(courseId, U2));
        long rows = countRows("SELECT COUNT(*) FROM learn_enrollment WHERE course_id = '" + courseId + "'");
        assertEquals(1, rows, "uk 幂等：仅一行");
    }

    @Test
    @DisplayName("enroll 边界：private 仅 owner（他人 404）；owner 可报自有 private；不存在 404")
    void enrollPrivateOwnerOnly() throws Exception {
        String privateCourse = createCourse(U1, "私密课", "private");
        expectFailure(ErrorCode.NOT_FOUND, "POST", "/api/learn/courses/{id}/enroll", null,
                Map.of("id", privateCourse), null, U2);
        HttpExchange owner = call("POST", "/api/learn/courses/{id}/enroll", null, Map.of("id", privateCourse), null, U1);
        assertEquals(200, ((LearnTestExchange.CapturedResponse) owner.response()).status(),
                "owner 可报名自有 private 课程（draft 亦可——private 才是保密边界）");
        expectFailure(ErrorCode.NOT_FOUND, "POST", "/api/learn/courses/{id}/enroll", null,
                Map.of("id", "no-such"), null, U1);
    }

    // ---------- enrollments 列表 ----------

    @Test
    @DisplayName("enrollments 列表：默认本人；courseId=owner/teacher 看全课程；普通学生仅本人；不存在 404")
    @SuppressWarnings("unchecked")
    void enrollmentsListScopes() throws Exception {
        String courseId = publishedFamilyCourse("范围课");
        String otherCourse = publishedFamilyCourse("范围课二");
        call("POST", "/api/learn/courses/{id}/enroll", null, Map.of("id", courseId), null, U1);
        call("POST", "/api/learn/courses/{id}/enroll", null, Map.of("id", courseId), null, U2);

        HttpExchange own = call("GET", "/api/learn/enrollments", null, Map.of(), null, U2);
        assertEquals(1, items(own).size(), "默认本人报名");

        HttpExchange ownerScope = call("GET", "/api/learn/enrollments", "courseId=" + courseId, Map.of(), null, U1);
        assertEquals(2, items(ownerScope).size(), "owner 看全课程报名");
        HttpExchange studentScope = call("GET", "/api/learn/enrollments", "courseId=" + courseId, Map.of(), null, U2);
        assertEquals(1, items(studentScope).size(), "非 owner 学生仅本人");
        HttpExchange otherCourseScope = call("GET", "/api/learn/enrollments", "courseId=" + otherCourse, Map.of(), null, U2);
        assertEquals(0, items(otherCourseScope).size(), "未报名课程仅本人口径 → 空");
        expectFailure(ErrorCode.NOT_FOUND, "GET", "/api/learn/enrollments", "courseId=no-such", Map.of(), null, U1);

        // teacher 成员（LRN-18 指派形态）：course_member active teacher → 全课程报名可见
        seedTeacher(courseId, U3);
        HttpExchange teacherScope = call("GET", "/api/learn/enrollments", "courseId=" + courseId, Map.of(), null, U3);
        assertEquals(2, items(teacherScope).size(), "teacher 成员可看本课程全部报名");
    }

    // ---------- 报名状态迁移 ----------

    @Test
    @DisplayName("报名状态：completed 服务端校验必修课时（缺失 422 missing[]）；active 直改 422；非本人 404；rev 可选")
    @SuppressWarnings("unchecked")
    void enrollmentStatusTransitions() throws Exception {
        String courseId = publishedFamilyCourse("完成课");
        String lessonId = firstLessonOf(courseId);
        call("POST", "/api/learn/courses/{id}/enroll", null, Map.of("id", courseId), null, U2);
        String enrollmentId = data.mapper(EnrollmentMapper.class).findByCourseAndUser(courseId, U2).getId();

        // 必修课时未完成 → 422 missing[]
        ApiException incomplete = expectFailure(ErrorCode.VALIDATION, "PUT", "/api/learn/enrollments/{id}", null,
                Map.of("id", enrollmentId), "{\"status\":\"completed\"}", U2);
        assertTrue(incomplete.getMessage().contains("missing="), "422 消息必须含 missing[]: " + incomplete.getMessage());
        assertTrue(incomplete.getMessage().contains(lessonId), "missing[] 必须含未完成课时 id");

        // 校验错误码形态
        expectFailure(ErrorCode.VALIDATION, "PUT", "/api/learn/enrollments/{id}", null,
                Map.of("id", enrollmentId), "{\"status\":\"active\"}", U2);
        expectFailure(ErrorCode.VALIDATION, "PUT", "/api/learn/enrollments/{id}", null,
                Map.of("id", enrollmentId), "{\"status\":\"bogus\"}", U2);
        expectFailure(ErrorCode.BAD_REQUEST, "PUT", "/api/learn/enrollments/{id}", null,
                Map.of("id", enrollmentId), "{}", U2);
        // 非本人 → 404（G16）
        expectFailure(ErrorCode.NOT_FOUND, "PUT", "/api/learn/enrollments/{id}", null,
                Map.of("id", enrollmentId), "{\"status\":\"dropped\"}", U1);

        // 必修完成 → completed 200 + completedAt
        call("PUT", "/api/learn/lessons/{id}/progress", null, Map.of("id", lessonId),
                "{\"status\":\"completed\"}", U2);
        HttpExchange completed = call("PUT", "/api/learn/enrollments/{id}", null, Map.of("id", enrollmentId),
                "{\"status\":\"completed\",\"rev\":0}", U2);
        Map<String, Object> body = (Map<String, Object>) ((LearnTestExchange.CapturedResponse) completed.response()).body();
        assertEquals("completed", body.get("status"));
        assertNotNull(body.get("completedAt"));
        // rev 可选：错误 rev → 409；不带 rev → 通过
        expectFailure(ErrorCode.CONFLICT, "PUT", "/api/learn/enrollments/{id}", null,
                Map.of("id", enrollmentId), "{\"status\":\"dropped\",\"rev\":99}", U2);
        HttpExchange dropped = call("PUT", "/api/learn/enrollments/{id}", null, Map.of("id", enrollmentId),
                "{\"status\":\"dropped\"}", U2);
        assertEquals("dropped", ((Map<String, Object>) ((LearnTestExchange.CapturedResponse) dropped.response()).body()).get("status"));
        assertNull(data.mapper(EnrollmentMapper.class).findById(enrollmentId).getCompletedAt(),
                "dropped 清空 completedAt");
    }

    // ---------- progress ----------

    @Test
    @DisplayName("progress upsert：三态切换+completed 强制 100+uk 幂等仅一行+in_progress 保留百分比")
    @SuppressWarnings("unchecked")
    void progressUpsertLifecycle() throws Exception {
        String courseId = publishedFamilyCourse("进度课");
        String lessonId = firstLessonOf(courseId);
        call("POST", "/api/learn/courses/{id}/enroll", null, Map.of("id", courseId), null, U2);
        String enrollmentId = data.mapper(EnrollmentMapper.class).findByCourseAndUser(courseId, U2).getId();

        HttpExchange started = call("PUT", "/api/learn/lessons/{id}/progress", null, Map.of("id", lessonId),
                "{\"status\":\"in_progress\",\"progressPercent\":40,\"positionStr\":\"00:12:30\"}", U2);
        assertEquals(200, ((LearnTestExchange.CapturedResponse) started.response()).status());
        Map<String, Object> body = (Map<String, Object>) ((LearnTestExchange.CapturedResponse) started.response()).body();
        assertEquals(40, body.get("progressPercent"));
        assertEquals("00:12:30", body.get("positionStr"));
        assertNotNull(body.get("startedAt"));
        assertTrue(RFC3339.matcher((String) body.get("startedAt")).matches());
        assertEquals(enrollmentId, body.get("enrollmentId"));

        // in_progress 不带百分比 → 保留已有
        HttpExchange kept = call("PUT", "/api/learn/lessons/{id}/progress", null, Map.of("id", lessonId),
                "{\"status\":\"in_progress\"}", U2);
        assertEquals(40, ((Map<String, Object>) ((LearnTestExchange.CapturedResponse) kept.response()).body()).get("progressPercent"));

        // completed → 强制 100 + completedAt；重复 upsert 仍一行（uk enrollment_id+lesson_id）
        HttpExchange done = call("PUT", "/api/learn/lessons/{id}/progress", null, Map.of("id", lessonId),
                "{\"status\":\"completed\"}", U2);
        Map<String, Object> doneBody = (Map<String, Object>) ((LearnTestExchange.CapturedResponse) done.response()).body();
        assertEquals(100, doneBody.get("progressPercent"));
        assertNotNull(doneBody.get("completedAt"));
        call("PUT", "/api/learn/lessons/{id}/progress", null, Map.of("id", lessonId),
                "{\"status\":\"completed\"}", U2);
        assertEquals(1, data.mapper(LessonProgressMapper.class).listByEnrollmentId(enrollmentId).size(),
                "uk 幂等：重复 upsert 仅一行");

        // not_started → 清零+清 completedAt
        HttpExchange reset = call("PUT", "/api/learn/lessons/{id}/progress", null, Map.of("id", lessonId),
                "{\"status\":\"not_started\"}", U2);
        Map<String, Object> resetBody = (Map<String, Object>) ((LearnTestExchange.CapturedResponse) reset.response()).body();
        assertEquals(0, resetBody.get("progressPercent"));
        assertNull(resetBody.get("completedAt"));
    }

    @Test
    @DisplayName("progress 校验与访问：status 非法 422/percent 越界 422/未报名 404/dropped 404/课时不存在 404")
    void progressValidationAndAccess() throws Exception {
        String courseId = publishedFamilyCourse("校验课");
        String lessonId = firstLessonOf(courseId);
        call("POST", "/api/learn/courses/{id}/enroll", null, Map.of("id", courseId), null, U2);

        expectFailure(ErrorCode.VALIDATION, "PUT", "/api/learn/lessons/{id}/progress", null,
                Map.of("id", lessonId), "{\"status\":\"finished\"}", U2);
        expectFailure(ErrorCode.VALIDATION, "PUT", "/api/learn/lessons/{id}/progress", null,
                Map.of("id", lessonId), "{\"status\":\"in_progress\",\"progressPercent\":150}", U2);
        expectFailure(ErrorCode.VALIDATION, "PUT", "/api/learn/lessons/{id}/progress", null,
                Map.of("id", lessonId), "{\"status\":\"in_progress\",\"progressPercent\":-1}", U2);
        expectFailure(ErrorCode.BAD_REQUEST, "PUT", "/api/learn/lessons/{id}/progress", null,
                Map.of("id", lessonId), "{\"progressPercent\":50}", U2);
        // 未报名 → 404（G16：无报名=无访问）
        expectFailure(ErrorCode.NOT_FOUND, "PUT", "/api/learn/lessons/{id}/progress", null,
                Map.of("id", lessonId), "{\"status\":\"in_progress\"}", U3);
        expectFailure(ErrorCode.NOT_FOUND, "PUT", "/api/learn/lessons/{id}/progress", null,
                Map.of("id", "no-such"), "{\"status\":\"in_progress\"}", U2);
        // dropped 报名 → 404
        String enrollmentId = data.mapper(EnrollmentMapper.class).findByCourseAndUser(courseId, U2).getId();
        call("PUT", "/api/learn/enrollments/{id}", null, Map.of("id", enrollmentId),
                "{\"status\":\"dropped\"}", U2);
        expectFailure(ErrorCode.NOT_FOUND, "PUT", "/api/learn/lessons/{id}/progress", null,
                Map.of("id", lessonId), "{\"status\":\"in_progress\"}", U2);
    }

    @Test
    @DisplayName("进度查询：courseId/enrollmentId 双口径+双缺 400+他人口径 404+limit 钳制")
    @SuppressWarnings("unchecked")
    void progressListQueries() throws Exception {
        String courseId = publishedFamilyCourse("查询课");
        String lessonId = firstLessonOf(courseId);
        call("POST", "/api/learn/courses/{id}/enroll", null, Map.of("id", courseId), null, U2);
        call("PUT", "/api/learn/lessons/{id}/progress", null, Map.of("id", lessonId),
                "{\"status\":\"in_progress\",\"progressPercent\":70}", U2);
        String enrollmentId = data.mapper(EnrollmentMapper.class).findByCourseAndUser(courseId, U2).getId();

        expectFailure(ErrorCode.BAD_REQUEST, "GET", "/api/learn/progress", null, Map.of(), null, U2);
        HttpExchange byCourse = call("GET", "/api/learn/progress", "courseId=" + courseId, Map.of(), null, U2);
        assertEquals(1, items(byCourse).size());
        HttpExchange byEnrollment = call("GET", "/api/learn/progress", "enrollmentId=" + enrollmentId, Map.of(), null, U2);
        Map<String, Object> body = (Map<String, Object>) ((LearnTestExchange.CapturedResponse) byEnrollment.response()).body();
        assertEquals(1, items(byEnrollment).size());
        Map<String, Object> progressItem = (Map<String, Object>) items(byEnrollment).get(0);
        assertEquals(70, progressItem.get("progressPercent"));
        assertEquals("in_progress", progressItem.get("status"));
        // 他人口径 → 404
        HttpExchange u1Enrolled = call("POST", "/api/learn/courses/{id}/enroll", null, Map.of("id", courseId), null, U1);
        String u1EnrollmentId = (String) ((Map<String, Object>) ((LearnTestExchange.CapturedResponse) u1Enrolled.response()).body()).get("id");
        expectFailure(ErrorCode.NOT_FOUND, "GET", "/api/learn/progress", "enrollmentId=" + u1EnrollmentId, Map.of(), null, U2);
        // 未报名课程 → 404
        String otherCourse = publishedFamilyCourse("查询课二");
        expectFailure(ErrorCode.NOT_FOUND, "GET", "/api/learn/progress", "courseId=" + otherCourse, Map.of(), null, U2);
        // limit 钳制（music/book 惯例：limit=0 → 1）
        HttpExchange clamped = call("GET", "/api/learn/progress", "courseId=" + courseId + "&limit=0", Map.of(), null, U2);
        assertEquals(1, ((Map<String, Object>) ((LearnTestExchange.CapturedResponse) clamped.response()).body()).get("limit"));
    }

    @Test
    @DisplayName("LRN-03 移课时不丢进度：lesson 移章节后进度行保留（lesson_id 锚定）")
    @SuppressWarnings("unchecked")
    void progressSurvivesLessonMove() throws Exception {
        String courseId = publishedFamilyCourse("移课课");
        String lessonId = firstLessonOf(courseId);
        call("POST", "/api/learn/courses/{id}/enroll", null, Map.of("id", courseId), null, U2);
        call("PUT", "/api/learn/lessons/{id}/progress", null, Map.of("id", lessonId),
                "{\"status\":\"in_progress\",\"progressPercent\":55}", U2);

        String ch2 = createChapter(courseId, U1, "第二章");
        call("PUT", "/api/learn/lessons/{id}", null, Map.of("id", lessonId),
                "{\"chapterId\":\"" + ch2 + "\",\"rev\":0}", U1);

        HttpExchange progress = call("GET", "/api/learn/progress", "courseId=" + courseId, Map.of(), null, U2);
        List<Map<String, Object>> items = items(progress);
        assertEquals(1, items.size());
        assertEquals(lessonId, items.get(0).get("lessonId"));
        assertEquals(55, items.get(0).get("progressPercent"), "移课时不丢进度");
        assertEquals("in_progress", items.get(0).get("status"));
    }

    @Test
    @DisplayName("路由注册完整性：报名/进度组 5 路由全部注册")
    void enrollmentRoutesAllRegistered() {
        String[][] routes = {
                {"POST", "/api/learn/courses/{id}/enroll"},
                {"GET", "/api/learn/enrollments"},
                {"PUT", "/api/learn/enrollments/{id}"},
                {"PUT", "/api/learn/lessons/{id}/progress"},
                {"GET", "/api/learn/progress"},
        };
        for (String[] route : routes) {
            assertNotNull(router.route(route[0], route[1]), "路由必须注册: " + route[0] + " " + route[1]);
        }
    }

    // ---------- 夹具 ----------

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

    private List<Map<String, Object>> items(HttpExchange response) {
        Map<String, Object> body = (Map<String, Object>) ((LearnTestExchange.CapturedResponse) response.response()).body();
        return (List<Map<String, Object>>) body.get("items");
    }

    /** 已发布 family 课程（一章一必修阅读课时）——发布校验的最小完备形态。 */
    private String publishedFamilyCourse(String title) throws Exception {
        String courseId = createCourse(U1, title, "family");
        String chapterId = createChapter(courseId, U1, "第一章");
        createLesson(chapterId, U1, "阅读课时", "reading");
        HttpExchange published = call("POST", "/api/learn/courses/{id}/publish", null, Map.of("id", courseId), null, U1);
        assertEquals(200, ((LearnTestExchange.CapturedResponse) published.response()).status());
        return courseId;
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

    private String firstLessonOf(String courseId) throws Exception {
        HttpExchange chapters = call("GET", "/api/learn/courses/{id}/chapters", null, Map.of("id", courseId), null, U1);
        List<Map<String, Object>> chapterItems = (List<Map<String, Object>>) ((Map<String, Object>) ((LearnTestExchange.CapturedResponse) chapters.response()).body()).get("items");
        HttpExchange lessons = call("GET", "/api/learn/chapters/{id}/lessons", null,
                Map.of("id", (String) chapterItems.get(0).get("id")), null, U1);
        List<Map<String, Object>> lessonItems = (List<Map<String, Object>>) ((Map<String, Object>) ((LearnTestExchange.CapturedResponse) lessons.response()).body()).get("items");
        return (String) lessonItems.get(0).get("id");
    }

    private void seedTeacher(String courseId, String userId) {
        com.bb_docs.hermitix.learn.model.CourseMember member = new com.bb_docs.hermitix.learn.model.CourseMember();
        member.setId(java.util.UUID.randomUUID().toString());
        member.setCourseId(courseId);
        member.setUserId(userId);
        member.setRole("teacher");
        member.setStatus("active");
        member.setUpdatedAt(java.time.LocalDateTime.now());
        member.setRev(0);
        member.setDeletedAt(null);
        data.mapper(com.bb_docs.hermitix.learn.mapper.CourseMemberMapper.class).insert(member);
    }

    private long countRows(String sql) {
        try (var conn = data.dataSource().getConnection();
             var st = conn.createStatement();
             var rs = st.executeQuery(sql)) {
            rs.next();
            return rs.getLong(1);
        } catch (Exception failure) {
            throw new IllegalStateException(failure);
        }
    }
}

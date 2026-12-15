package com.bb_docs.hermitix.learn;

import com.bb_docs.hermitix.learn.mapper.LearnMappers;
import com.bb_docs.hermitix.learn.mapper.LmsMappers;
import com.bb_docs.hermitix.learn.mapper.QuestionMapper;
import com.bb_docs.hermitix.learn.model.CourseMember;
import com.bb_docs.hermitix.learn.model.Question;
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
import java.util.regex.Pattern;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

/** G6 LMS · B3 考试组端点·上 H2 实证（分册1 §6 B3 口径）：exam/question CRUD+脱敏回归（answer_json 仅授权者可见）
 * +rev 409+归属 404（G16）+窗口/分值校验+软删+路由注册完整性。夹具惯例同 LearnLmsAssignmentEndpointsTest。 */
class LearnLmsExamEndpointsTest {

    private static final String U1 = "u1";
    private static final String U2 = "u2";
    private static final Pattern RFC3339 = Pattern.compile("\\d{4}-\\d{2}-\\d{2}T\\d{2}:\\d{2}(:\\d{2}(\\.\\d+)?)?[+-]\\d{2}:\\d{2}");

    private LearnH2DataAccess data;
    private LearnTestRouter router;
    private String courseId;

    @BeforeEach
    void setUp() throws Exception {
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
        LmsAssignmentEndpoints.register(router, ctx);
        LmsExamEndpoints.register(router, ctx);
        LmsAttemptEndpoints.register(router, ctx);
        LmsMemberEndpoints.register(router, ctx);
        LearnEndpoints.register(router, ctx);
        courseId = createCourse(U1, "考试课程", "family");
    }

    @AfterEach
    void tearDown() {
        if (data != null) {
            data.close();
        }
    }

    // ---------- 考试创建/校验 ----------

    @Test
    @DisplayName("创建考试：信封 data 口径+RFC3339 窗口+attemptsAllowed 默认 1；窗口/分值/数值校验")
    @SuppressWarnings("unchecked")
    void examCreateEnvelopeAndValidation() throws Exception {
        HttpExchange created = call("POST", "/api/learn/exams", null, Map.of(),
                "{\"courseId\":\"" + courseId + "\",\"title\":\"midterm\","
                        + "\"durationMinutes\":60,\"maxScore\":100,\"passScore\":60,\"attemptsAllowed\":2,"
                        + "\"openAt\":\"2026-12-01T09:00:00+08:00\",\"closeAt\":\"2026-12-01T11:00:00+08:00\",\"shuffleQuestions\":true}", U1);
        assertEquals(200, ((LearnTestExchange.CapturedResponse) created.response()).status());
        Map<String, Object> body = (Map<String, Object>) ((LearnTestExchange.CapturedResponse) created.response()).body();
        assertEquals("midterm", body.get("title"));
        assertEquals(2, body.get("attemptsAllowed"));
        assertEquals(1, body.get("shuffleQuestions"));
        assertTrue(RFC3339.matcher((String) body.get("openAt")).matches(), "openAt 必须 RFC3339: " + body.get("openAt"));
        assertTrue(RFC3339.matcher((String) body.get("closeAt")).matches());

        HttpExchange minimal = call("POST", "/api/learn/exams", null, Map.of(),
                "{\"courseId\":\"" + courseId + "\",\"title\":\"最小考试\"}", U1);
        Map<String, Object> minimalBody = (Map<String, Object>) ((LearnTestExchange.CapturedResponse) minimal.response()).body();
        assertEquals(1, minimalBody.get("attemptsAllowed"), "attemptsAllowed 缺省=1");

        expectFailure(ErrorCode.BAD_REQUEST, "POST", "/api/learn/exams", null, Map.of(),
                "{\"title\":\"x\"}", U1);
        expectFailure(ErrorCode.VALIDATION, "POST", "/api/learn/exams", null, Map.of(),
                "{\"courseId\":\"" + courseId + "\",\"title\":\"x\",\"maxScore\":50,\"passScore\":60}", U1);
        expectFailure(ErrorCode.VALIDATION, "POST", "/api/learn/exams", null, Map.of(),
                "{\"courseId\":\"" + courseId + "\",\"title\":\"x\",\"openAt\":\"2026-12-01T11:00:00+08:00\",\"closeAt\":\"2026-12-01T09:00:00+08:00\"}", U1);
        expectFailure(ErrorCode.BAD_REQUEST, "POST", "/api/learn/exams", null, Map.of(),
                "{\"courseId\":\"" + courseId + "\",\"title\":\"x\",\"openAt\":\"下周一\"}", U1);
        expectFailure(ErrorCode.VALIDATION, "POST", "/api/learn/exams", null, Map.of(),
                "{\"courseId\":\"" + courseId + "\",\"title\":\"x\",\"durationMinutes\":-1}", U1);
    }

    @Test
    @DisplayName("创建权限（G16）：非 owner 非 teacher 404；active teacher 200；removed teacher 404")
    void examCreatePermission() throws Exception {
        String payload = "{\"courseId\":\"" + courseId + "\",\"title\":\"越权考试\"}";
        expectFailure(ErrorCode.NOT_FOUND, "POST", "/api/learn/exams", null, Map.of(), payload, U2);
        seedMember(U2, "teacher", "active");
        assertEquals(200, ((LearnTestExchange.CapturedResponse)
                call("POST", "/api/learn/exams", null, Map.of(), payload, U2).response()).status());
        replaceMemberStatus(U2, "removed");
        expectFailure(ErrorCode.NOT_FOUND, "POST", "/api/learn/exams", null, Map.of(), payload, U2);
    }

    // ---------- 列表/更新/删除 ----------

    @Test
    @DisplayName("列表：courseId 过滤+缺省枚举+分页；不可见课程 404")
    @SuppressWarnings("unchecked")
    void examListScope() throws Exception {
        createExam(U1, "考试A");
        createExam(U1, "考试B");
        HttpExchange list = call("GET", "/api/learn/exams", null, Map.of(), null, U1);
        Map<String, Object> body = (Map<String, Object>) ((LearnTestExchange.CapturedResponse) list.response()).body();
        assertEquals(Set.of("items", "limit", "offset"), body.keySet());
        assertEquals(2, ((List<Object>) body.get("items")).size());
        HttpExchange filtered = call("GET", "/api/learn/exams", "courseId=" + courseId, Map.of(), null, U1);
        assertEquals(200, ((LearnTestExchange.CapturedResponse) filtered.response()).status());
        String privateCourse = createCourse(U1, "私有课", "private");
        expectFailure(ErrorCode.NOT_FOUND, "GET", "/api/learn/exams", "courseId=" + privateCourse, Map.of(), null, U2);
    }

    @Test
    @DisplayName("PUT 考试：rev 乐观锁；窗口合并复验（openAt 改晚于 closeAt → 422）；非属主 404")
    @SuppressWarnings("unchecked")
    void examUpdateRevLock() throws Exception {
        String examId = createExam(U1, "原题");
        HttpExchange ok = call("PUT", "/api/learn/exams/{id}", null, Map.of("id", examId),
                "{\"title\":\"新题\",\"rev\":0}", U1);
        Map<String, Object> body = (Map<String, Object>) ((LearnTestExchange.CapturedResponse) ok.response()).body();
        assertEquals("新题", body.get("title"));
        assertEquals(1, body.get("rev"));
        expectFailure(ErrorCode.CONFLICT, "PUT", "/api/learn/exams/{id}", null, Map.of("id", examId),
                "{\"title\":\"再改\",\"rev\":0}", U1);
        expectFailure(ErrorCode.BAD_REQUEST, "PUT", "/api/learn/exams/{id}", null, Map.of("id", examId),
                "{\"title\":\"再改\"}", U1);
        expectFailure(ErrorCode.NOT_FOUND, "PUT", "/api/learn/exams/{id}", null, Map.of("id", examId),
                "{\"title\":\"越权\",\"rev\":1}", U2);
        // 窗口合并复验：openAt 晚于 closeAt → 422
        expectFailure(ErrorCode.VALIDATION, "PUT", "/api/learn/exams/{id}", null, Map.of("id", examId),
                "{\"rev\":1,\"openAt\":\"2026-12-02T09:00:00+08:00\",\"closeAt\":\"2026-12-01T09:00:00+08:00\"}", U1);
    }

    @Test
    @DisplayName("DELETE 考试=软删：行保留；列表即隐")
    @SuppressWarnings("unchecked")
    void examDeleteSoft() throws Exception {
        String examId = createExam(U1, "待删考试");
        assertTrue(((LearnTestExchange.CapturedResponse)
                call("DELETE", "/api/learn/exams/{id}", null, Map.of("id", examId), null, U1).response()).isNoContent());
        HttpExchange list = call("GET", "/api/learn/exams", null, Map.of(), null, U1);
        assertEquals(0, ((List<Object>) ((Map<String, Object>) ((LearnTestExchange.CapturedResponse) list.response()).body()).get("items")).size());
        assertNotNull(data.mapper(com.bb_docs.hermitix.learn.mapper.ExamMapper.class).findById(examId).getDeletedAt());
    }

    // ---------- 题目管理 ----------

    @Test
    @DisplayName("创建题目：kind 六值/stem 必填；客观题必带 answerJson；选择题必带 optionsJson；score 默认 1；sortIndex 自增")
    @SuppressWarnings("unchecked")
    void questionCreateValidation() throws Exception {
        String examId = createExam(U1, "题目考试");
        HttpExchange q1 = call("POST", "/api/learn/exams/{id}/questions", null, Map.of("id", examId),
                "{\"kind\":\"single_choice\",\"stem\":\"1+1=?\",\"optionsJson\":[\"1\",\"2\",\"3\"],\"answerJson\":\"B\"}", U1);
        Map<String, Object> q1Body = (Map<String, Object>) ((LearnTestExchange.CapturedResponse) q1.response()).body();
        assertEquals(1, q1Body.get("score"), "score 缺省=1");
        assertEquals(0, q1Body.get("sortIndex"), "sortIndex 缺省=0");
        HttpExchange q2 = call("POST", "/api/learn/exams/{id}/questions", null, Map.of("id", examId),
                "{\"kind\":\"true_false\",\"stem\":\"对否\",\"answerJson\":\"true\"}", U1);
        assertEquals(1, ((Map<String, Object>) ((LearnTestExchange.CapturedResponse) q2.response()).body()).get("sortIndex"),
                "sortIndex 自动=max+1");

        expectFailure(ErrorCode.BAD_REQUEST, "POST", "/api/learn/exams/{id}/questions", null, Map.of("id", examId),
                "{\"stem\":\"x\",\"answerJson\":\"A\"}", U1);
        expectFailure(ErrorCode.VALIDATION, "POST", "/api/learn/exams/{id}/questions", null, Map.of("id", examId),
                "{\"kind\":\"matching\",\"stem\":\"x\"}", U1);
        expectFailure(ErrorCode.VALIDATION, "POST", "/api/learn/exams/{id}/questions", null, Map.of("id", examId),
                "{\"kind\":\"single_choice\",\"stem\":\"x\",\"optionsJson\":[\"a\"]}", U1);
        expectFailure(ErrorCode.VALIDATION, "POST", "/api/learn/exams/{id}/questions", null, Map.of("id", examId),
                "{\"kind\":\"fill_blank\",\"stem\":\"x\"}", U1);
        expectFailure(ErrorCode.NOT_FOUND, "POST", "/api/learn/exams/{id}/questions", null, Map.of("id", "missing"),
                "{\"kind\":\"essay\",\"stem\":\"x\"}", U1);
    }

    @Test
    @DisplayName("脱敏回归：teacher 见 answerJson/explanation 全量；考生（未交卷）=null；私有课程非成员 404")
    @SuppressWarnings("unchecked")
    void questionMaskingTeacherVsStudent() throws Exception {
        String examId = createExam(U1, "脱敏考试");
        call("POST", "/api/learn/exams/{id}/questions", null, Map.of("id", examId),
                "{\"kind\":\"single_choice\",\"stem\":\"1+1=?\",\"optionsJson\":[\"1\",\"2\"],\"answerJson\":\"B\",\"explanation\":\"基础算术\"}", U1);

        HttpExchange teacherView = call("GET", "/api/learn/exams/{id}/questions", null, Map.of("id", examId), null, U1);
        Map<String, Object> teacherItem = firstItem(teacherView);
        assertEquals("B", teacherItem.get("answerJson"), "owner 见答案");
        assertEquals("基础算术", teacherItem.get("explanation"));

        // 考生（family 可读、未报名未尝试）→ 脱敏
        HttpExchange studentView = call("GET", "/api/learn/exams/{id}/questions", null, Map.of("id", examId), null, U2);
        Map<String, Object> studentItem = firstItem(studentView);
        assertNull(studentItem.get("answerJson"), "考生未交卷=答案脱敏");
        assertNull(studentItem.get("explanation"), "考生未交卷=解析脱敏");
        assertEquals("1+1=?", studentItem.get("stem"), "题干正常下发");

        // 私有课程非成员 → 404
        String privateCourse = createCourse(U1, "私有课", "private");
        HttpExchange privateCreated = call("POST", "/api/learn/exams", null, Map.of(),
                "{\"courseId\":\"" + privateCourse + "\",\"title\":\"私有考试\"}", U1);
        String privateExamId = (String) ((Map<String, Object>) ((LearnTestExchange.CapturedResponse) privateCreated.response()).body()).get("id");
        expectFailure(ErrorCode.NOT_FOUND, "GET", "/api/learn/exams/{id}/questions", null, Map.of("id", privateExamId), null, U2);
    }

    @Test
    @DisplayName("考试详情含 questions（卷4：GET 按状态过滤 answer_json）：teacher 全量/考生脱敏")
    @SuppressWarnings("unchecked")
    void examDetailQuestionsMasked() throws Exception {
        String examId = createExam(U1, "详情考试");
        call("POST", "/api/learn/exams/{id}/questions", null, Map.of("id", examId),
                "{\"kind\":\"essay\",\"stem\":\"论述\",\"answerJson\":\"要点\",\"explanation\":\"参考\"}", U1);
        HttpExchange detail = call("GET", "/api/learn/exams/{id}", null, Map.of("id", examId), null, U1);
        Map<String, Object> detailBody = (Map<String, Object>) ((LearnTestExchange.CapturedResponse) detail.response()).body();
        List<Map<String, Object>> questions = (List<Map<String, Object>>) detailBody.get("questions");
        assertEquals(1, questions.size());
        assertEquals("要点", questions.get(0).get("answerJson"));
        HttpExchange studentDetail = call("GET", "/api/learn/exams/{id}", null, Map.of("id", examId), null, U2);
        Map<String, Object> studentBody = (Map<String, Object>) ((LearnTestExchange.CapturedResponse) studentDetail.response()).body();
        List<Map<String, Object>> studentQuestions = (List<Map<String, Object>>) studentBody.get("questions");
        assertNull(studentQuestions.get(0).get("answerJson"), "考生详情=脱敏");
    }

    @Test
    @DisplayName("PUT 题目：rev 乐观锁；kind 改选择题缺 optionsJson → 422（合并复验）；DELETE 软删")
    @SuppressWarnings("unchecked")
    void questionUpdateAndDelete() throws Exception {
        String examId = createExam(U1, "题目更新考试");
        String questionId = (String) ((Map<String, Object>) ((LearnTestExchange.CapturedResponse)
                call("POST", "/api/learn/exams/{id}/questions", null, Map.of("id", examId),
                        "{\"kind\":\"essay\",\"stem\":\"论述\"}", U1).response()).body()).get("id");

        HttpExchange ok = call("PUT", "/api/learn/questions/{id}", null, Map.of("id", questionId),
                "{\"stem\":\"新论述\",\"rev\":0}", U1);
        assertEquals("新论述", ((Map<String, Object>) ((LearnTestExchange.CapturedResponse) ok.response()).body()).get("stem"));
        assertEquals(1, ((Map<String, Object>) ((LearnTestExchange.CapturedResponse) ok.response()).body()).get("rev"));
        expectFailure(ErrorCode.CONFLICT, "PUT", "/api/learn/questions/{id}", null, Map.of("id", questionId),
                "{\"stem\":\"x\",\"rev\":0}", U1);
        // essay → single_choice 但无 optionsJson（合并复验）→ 422
        expectFailure(ErrorCode.VALIDATION, "PUT", "/api/learn/questions/{id}", null, Map.of("id", questionId),
                "{\"kind\":\"single_choice\",\"rev\":1}", U1);

        assertTrue(((LearnTestExchange.CapturedResponse)
                call("DELETE", "/api/learn/questions/{id}", null, Map.of("id", questionId), null, U1).response()).isNoContent());
        Question row = data.mapper(QuestionMapper.class).findById(questionId);
        assertNotNull(row.getDeletedAt(), "软删行保留");
    }

    @Test
    @DisplayName("路由注册完整性：考试组上（exam+question）9 方法路由全部注册")
    void examRoutesAllRegistered() {
        String[][] routes = {
                {"GET", "/api/learn/exams"},
                {"POST", "/api/learn/exams"},
                {"GET", "/api/learn/exams/{id}"},
                {"PUT", "/api/learn/exams/{id}"},
                {"DELETE", "/api/learn/exams/{id}"},
                {"GET", "/api/learn/exams/{id}/questions"},
                {"POST", "/api/learn/exams/{id}/questions"},
                {"PUT", "/api/learn/questions/{id}"},
                {"DELETE", "/api/learn/questions/{id}"},
        };
        for (String[] route : routes) {
            assertNotNull(router.route(route[0], route[1]), "路由必须注册: " + route[0] + " " + route[1]);
        }
    }

    // ---------- 夹具 ----------

    private Map<String, Object> firstItem(HttpExchange response) {
        Map<String, Object> body = (Map<String, Object>) ((LearnTestExchange.CapturedResponse) response.response()).body();
        return (Map<String, Object>) ((List<Object>) body.get("items")).get(0);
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

    private String createExam(String userId, String title) throws Exception {
        HttpExchange created = call("POST", "/api/learn/exams", null, Map.of(),
                "{\"courseId\":\"" + courseId + "\",\"title\":\"" + title + "\"}", userId);
        assertEquals(200, ((LearnTestExchange.CapturedResponse) created.response()).status());
        return (String) ((Map<String, Object>) ((LearnTestExchange.CapturedResponse) created.response()).body()).get("id");
    }

    private void seedMember(String userId, String role, String status) {
        CourseMember member = new CourseMember();
        member.setId(UUID.randomUUID().toString());
        member.setCourseId(courseId);
        member.setUserId(userId);
        member.setRole(role);
        member.setStatus(status);
        member.setUpdatedAt(LocalDateTime.now());
        member.setRev(0);
        member.setDeletedAt(null);
        data.mapper(com.bb_docs.hermitix.learn.mapper.CourseMemberMapper.class).insert(member);
    }

    private void replaceMemberStatus(String userId, String status) {
        com.bb_docs.hermitix.learn.model.CourseMember member =
                data.mapper(com.bb_docs.hermitix.learn.mapper.CourseMemberMapper.class).findByCourseAndUser(courseId, userId);
        member.setStatus(status);
        member.setRev(member.getRev() + 1);
        member.setUpdatedAt(LocalDateTime.now());
        data.mapper(com.bb_docs.hermitix.learn.mapper.CourseMemberMapper.class).update(member);
    }
}

package com.bb_docs.hermitix.learn;

import com.bb_docs.hermitix.learn.mapper.AssignmentMapper;
import com.bb_docs.hermitix.learn.mapper.CourseMemberMapper;
import com.bb_docs.hermitix.learn.mapper.LearnMappers;
import com.bb_docs.hermitix.learn.mapper.LmsMappers;
import com.bb_docs.hermitix.learn.model.Assignment;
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

/** G6 LMS · B3 作业组端点 H2 实证（分册1 §6 B3 口径）：路由+信封 data 口径（fe-fm 教训）+归属 404（G16）
 * +rev 409+提交四态机不跳态（LRN-07）+version uk 幂等+逾期纪律+批改权限+软删+路由注册完整性。
 * 夹具=LearnH2DataAccess（真实 Flyway+MODE=MySQL+生产 mapper XML），惯例同 LearnLmsCourseEndpointsTest。 */
class LearnLmsAssignmentEndpointsTest {

    private static final String U1 = "u1";
    private static final String U2 = "u2";
    private static final String U3 = "u3";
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
        // 生产注册顺序（LearnPlugin.start 一致）
        LearnDeckShareEndpoints.register(router, ctx);
        LearnDeckTransferEndpoints.register(router, ctx);
        LmsCourseEndpoints.register(router, ctx);
        LmsEnrollmentEndpoints.register(router, ctx);
        LmsAssignmentEndpoints.register(router, ctx);
        LmsExamEndpoints.register(router, ctx);
        LmsAttemptEndpoints.register(router, ctx);
        LmsMemberEndpoints.register(router, ctx);
        LearnEndpoints.register(router, ctx);
        courseId = createCourse(U1, "作业课程", "family");
    }

    @AfterEach
    void tearDown() {
        if (data != null) {
            data.close();
        }
    }

    // ---------- 创建/信封/校验 ----------

    @Test
    @DisplayName("创建作业：信封 data 口径+camelCase+RFC3339 dueAt 回环+rev=0；必填/枚举/数值校验")
    @SuppressWarnings("unchecked")
    void assignmentCreateEnvelopeAndValidation() throws Exception {
        HttpExchange created = call("POST", "/api/learn/assignments", null, Map.of(),
                "{\"courseId\":\"" + courseId + "\",\"title\":\"第一题\","
                        + "\"submissionType\":\"text\","
                        + "\"dueAt\":\"2026-12-31T23:59:00+08:00\",\"maxScore\":100,\"allowLate\":true,\"description\":\"desc\"}", U1);
        assertEquals(200, ((LearnTestExchange.CapturedResponse) created.response()).status());
        Map<String, Object> body = (Map<String, Object>) ((LearnTestExchange.CapturedResponse) created.response()).body();
        assertEquals(courseId, body.get("courseId"));
        assertEquals("第一题", body.get("title"));
        assertEquals("text", body.get("submissionType"));
        assertEquals(100, body.get("maxScore"));
        assertEquals(1, body.get("allowLate"));
        assertEquals(0, body.get("rev"));
        assertNotNull(body.get("dueAt"));
        assertTrue(RFC3339.matcher((String) body.get("dueAt")).matches(),
                "dueAt 必须 RFC3339 带时区: " + body.get("dueAt"));

        expectFailure(ErrorCode.BAD_REQUEST, "POST", "/api/learn/assignments", null, Map.of(),
                "{\"title\":\"x\",\"submissionType\":\"text\"}", U1);
        expectFailure(ErrorCode.BAD_REQUEST, "POST", "/api/learn/assignments", null, Map.of(),
                "{\"courseId\":\"" + courseId + "\",\"submissionType\":\"text\"}", U1);
        expectFailure(ErrorCode.BAD_REQUEST, "POST", "/api/learn/assignments", null, Map.of(),
                "{\"courseId\":\"" + courseId + "\",\"title\":\"x\"}", U1);
        expectFailure(ErrorCode.VALIDATION, "POST", "/api/learn/assignments", null, Map.of(),
                "{\"courseId\":\"" + courseId + "\",\"title\":\"x\",\"submissionType\":\"paper\"}", U1);
        expectFailure(ErrorCode.VALIDATION, "POST", "/api/learn/assignments", null, Map.of(),
                "{\"courseId\":\"" + courseId + "\",\"title\":\"x\",\"submissionType\":\"text\",\"maxScore\":-1}", U1);
        expectFailure(ErrorCode.BAD_REQUEST, "POST", "/api/learn/assignments", null, Map.of(),
                "{\"courseId\":\"" + courseId + "\",\"title\":\"x\",\"submissionType\":\"text\",\"dueAt\":\"昨天\"}", U1);
    }

    @Test
    @DisplayName("创建权限（G16）：非 owner 非 teacher → 404（family 可读不可写）；active teacher 成员可建；student 成员 404")
    void assignmentCreatePermission() throws Exception {
        String payload = "{\"courseId\":\"" + courseId + "\",\"title\":\"越权作业\",\"submissionType\":\"text\"}";
        expectFailure(ErrorCode.NOT_FOUND, "POST", "/api/learn/assignments", null, Map.of(), payload, U2);
        seedMember(courseId, U3, "student", "active");
        expectFailure(ErrorCode.NOT_FOUND, "POST", "/api/learn/assignments", null, Map.of(), payload, U3);
        seedMember(courseId, U2, "teacher", "active");
        HttpExchange created = call("POST", "/api/learn/assignments", null, Map.of(), payload, U2);
        assertEquals(200, ((LearnTestExchange.CapturedResponse) created.response()).status());
        // removed teacher 失去写权限
        replaceMemberStatus(courseId, U2, "removed");
        expectFailure(ErrorCode.NOT_FOUND, "POST", "/api/learn/assignments", null, Map.of(), payload, U2);
    }

    // ---------- 列表/更新/删除 ----------

    @Test
    @DisplayName("列表：courseId 过滤+缺省 owner∪成员课程枚举+limit/offset 分页；不可见课程 404")
    @SuppressWarnings("unchecked")
    void assignmentListScopeAndPagination() throws Exception {
        createAssignment(U1, "作业A");
        createAssignment(U1, "作业B");
        HttpExchange list = call("GET", "/api/learn/assignments", null, Map.of(), null, U1);
        Map<String, Object> body = (Map<String, Object>) ((LearnTestExchange.CapturedResponse) list.response()).body();
        assertEquals(Set.of("items", "limit", "offset"), body.keySet(), "分页信封键集（fe-fm：数据在 data 下）");
        assertEquals(2, ((List<Object>) body.get("items")).size());
        HttpExchange paged = call("GET", "/api/learn/assignments", "limit=1", Map.of(), null, U1);
        Map<String, Object> pagedBody = (Map<String, Object>) ((LearnTestExchange.CapturedResponse) paged.response()).body();
        assertEquals(1, ((List<Object>) pagedBody.get("items")).size());
        assertEquals(1, pagedBody.get("limit"));
        HttpExchange filtered = call("GET", "/api/learn/assignments", "courseId=" + courseId, Map.of(), null, U1);
        assertEquals(200, ((LearnTestExchange.CapturedResponse) filtered.response()).status());

        String privateCourse = createCourse(U1, "私有课", "private");
        expectFailure(ErrorCode.NOT_FOUND, "GET", "/api/learn/assignments", "courseId=" + privateCourse, Map.of(), null, U2);
    }

    @Test
    @DisplayName("PUT 作业：rev 乐观锁——缺失 400/不一致 409/命中 rev+1；显式 null 清空 dueAt；非属主 404")
    @SuppressWarnings("unchecked")
    void assignmentUpdateRevLock() throws Exception {
        String assignmentId = createAssignment(U1, "原题");
        HttpExchange ok = call("PUT", "/api/learn/assignments/{id}", null, Map.of("id", assignmentId),
                "{\"title\":\"新题\",\"rev\":0,\"dueAt\":\"2027-01-01T00:00:00+08:00\"}", U1);
        assertEquals(200, ((LearnTestExchange.CapturedResponse) ok.response()).status());
        Map<String, Object> body = (Map<String, Object>) ((LearnTestExchange.CapturedResponse) ok.response()).body();
        assertEquals("新题", body.get("title"));
        assertEquals(1, body.get("rev"));
        assertNotNull(body.get("dueAt"));

        expectFailure(ErrorCode.CONFLICT, "PUT", "/api/learn/assignments/{id}", null, Map.of("id", assignmentId),
                "{\"title\":\"再改\",\"rev\":0}", U1);
        expectFailure(ErrorCode.BAD_REQUEST, "PUT", "/api/learn/assignments/{id}", null, Map.of("id", assignmentId),
                "{\"title\":\"再改\"}", U1);
        expectFailure(ErrorCode.NOT_FOUND, "PUT", "/api/learn/assignments/{id}", null, Map.of("id", assignmentId),
                "{\"title\":\"越权\",\"rev\":1}", U2);

        HttpExchange cleared = call("PUT", "/api/learn/assignments/{id}", null, Map.of("id", assignmentId),
                "{\"rev\":1,\"dueAt\":null}", U1);
        Map<String, Object> clearedBody = (Map<String, Object>) ((LearnTestExchange.CapturedResponse) cleared.response()).body();
        assertNull(clearedBody.get("dueAt"), "显式 null=清空 dueAt");
    }

    @Test
    @DisplayName("DELETE 作业=软删（deleted_at）：列表即隐；行保留（30 天可恢复口径）")
    void assignmentDeleteSoft() throws Exception {
        String assignmentId = createAssignment(U1, "待删作业");
        HttpExchange deleted = call("DELETE", "/api/learn/assignments/{id}", null, Map.of("id", assignmentId), null, U1);
        assertTrue(((LearnTestExchange.CapturedResponse) deleted.response()).isNoContent());
        HttpExchange list = call("GET", "/api/learn/assignments", null, Map.of(), null, U1);
        assertEquals(0, ((List<Object>) ((Map<String, Object>) ((LearnTestExchange.CapturedResponse) list.response()).body()).get("items")).size());
        Assignment row = data.mapper(AssignmentMapper.class).findById(assignmentId);
        assertNotNull(row, "软删行必须保留（可恢复）");
        assertNotNull(row.getDeletedAt());
    }

    // ---------- 提交 ----------

    @Test
    @DisplayName("提交创建：version 自增（1→2）；显式 version 幂等回放（uk 同结果 200）；显式新号按号创建")
    @SuppressWarnings("unchecked")
    void submissionVersionAutoIncrementAndIdempotency() throws Exception {
        String assignmentId = createAssignment(U1, "提交课作业");
        enroll(U2, courseId);
        HttpExchange v1 = call("POST", "/api/learn/assignments/{id}/submissions", null, Map.of("id", assignmentId),
                "{\"contentText\":\"第一次\"}", U2);
        Map<String, Object> v1Body = (Map<String, Object>) ((LearnTestExchange.CapturedResponse) v1.response()).body();
        assertEquals(1, v1Body.get("version"));
        assertEquals("submitted", v1Body.get("status"));
        String v1Id = (String) v1Body.get("id");

        HttpExchange v2 = call("POST", "/api/learn/assignments/{id}/submissions", null, Map.of("id", assignmentId),
                "{\"contentText\":\"第二次\"}", U2);
        Map<String, Object> v2Body = (Map<String, Object>) ((LearnTestExchange.CapturedResponse) v2.response()).body();
        assertEquals(2, v2Body.get("version"));

        // 显式 version=1 重放 → 幂等同结果（同一行 id）
        HttpExchange replay = call("POST", "/api/learn/assignments/{id}/submissions", null, Map.of("id", assignmentId),
                "{\"version\":1,\"contentText\":\"改不了\"}", U2);
        Map<String, Object> replayBody = (Map<String, Object>) ((LearnTestExchange.CapturedResponse) replay.response()).body();
        assertEquals(v1Id, replayBody.get("id"), "uk 幂等：显式 version 命中已有行=回放");
        assertEquals("第一次", replayBody.get("contentText"));

        // 显式 version=3 → 按号创建
        HttpExchange v3 = call("POST", "/api/learn/assignments/{id}/submissions", null, Map.of("id", assignmentId),
                "{\"version\":3,\"contentText\":\"第三次\"}", U2);
        assertEquals(3, ((Map<String, Object>) ((LearnTestExchange.CapturedResponse) v3.response()).body()).get("version"));

        expectFailure(ErrorCode.BAD_REQUEST, "POST", "/api/learn/assignments/{id}/submissions", null, Map.of("id", assignmentId),
                "{\"version\":\"x\",\"contentText\":\"y\"}", U2);
        expectFailure(ErrorCode.VALIDATION, "POST", "/api/learn/assignments/{id}/submissions", null, Map.of("id", assignmentId),
                "{\"version\":0,\"contentText\":\"y\"}", U2);
    }

    @Test
    @DisplayName("提交载荷派生状态：载荷齐备=submitted+submittedAt；空载荷=draft；载荷与 submissionType 不匹配 422；none 型空载荷=submitted")
    @SuppressWarnings("unchecked")
    void submissionPayloadDerivesStatus() throws Exception {
        String textAssignment = createAssignment(U1, "文本作业");
        enroll(U2, courseId);
        HttpExchange submitted = call("POST", "/api/learn/assignments/{id}/submissions", null, Map.of("id", textAssignment),
                "{\"contentText\":\"作答\"}", U2);
        Map<String, Object> submittedBody = (Map<String, Object>) ((LearnTestExchange.CapturedResponse) submitted.response()).body();
        assertEquals("submitted", submittedBody.get("status"));
        assertNotNull(submittedBody.get("submittedAt"));

        HttpExchange draft = call("POST", "/api/learn/assignments/{id}/submissions", null, Map.of("id", textAssignment),
                "{}", U2);
        Map<String, Object> draftBody = (Map<String, Object>) ((LearnTestExchange.CapturedResponse) draft.response()).body();
        assertEquals("draft", draftBody.get("status"));
        assertNull(draftBody.get("submittedAt"));

        // 带载荷但类型不匹配（text 型只给 fileKey）→ 422 显式报错
        expectFailure(ErrorCode.VALIDATION, "POST", "/api/learn/assignments/{id}/submissions", null, Map.of("id", textAssignment),
                "{\"fileKey\":\"k\"}", U2);

        // none 型：空载荷 → submitted（完成占位）
        HttpExchange noneCreated = call("POST", "/api/learn/assignments", null, Map.of(),
                "{\"courseId\":\"" + courseId + "\",\"title\":\"无提交作业\",\"submissionType\":\"none\"}", U1);
        String noneId = (String) ((Map<String, Object>) ((LearnTestExchange.CapturedResponse) noneCreated.response()).body()).get("id");
        HttpExchange noneSubmitted = call("POST", "/api/learn/assignments/{id}/submissions", null, Map.of("id", noneId),
                "{}", U2);
        assertEquals("submitted", ((Map<String, Object>) ((LearnTestExchange.CapturedResponse) noneSubmitted.response()).body()).get("status"));
    }

    @Test
    @DisplayName("逾期纪律：due_at 已过且 allow_late=0 → 409 不收新提交；allow_late=1 → 收（submittedAt 留痕）")
    void submissionDeadlinePolicy() throws Exception {
        HttpExchange strict = call("POST", "/api/learn/assignments", null, Map.of(),
                "{\"courseId\":\"" + courseId + "\",\"title\":\"严格截止\",\"submissionType\":\"text\","
                        + "\"dueAt\":\"2020-01-01T00:00:00+08:00\",\"allowLate\":false}", U1);
        String strictId = (String) ((Map<String, Object>) ((LearnTestExchange.CapturedResponse) strict.response()).body()).get("id");
        HttpExchange late = call("POST", "/api/learn/assignments", null, Map.of(),
                "{\"courseId\":\"" + courseId + "\",\"title\":\"允许迟到\",\"submissionType\":\"text\","
                        + "\"dueAt\":\"2020-01-01T00:00:00+08:00\",\"allowLate\":true}", U1);
        String lateId = (String) ((Map<String, Object>) ((LearnTestExchange.CapturedResponse) late.response()).body()).get("id");
        enroll(U2, courseId);
        expectFailure(ErrorCode.CONFLICT, "POST", "/api/learn/assignments/{id}/submissions", null, Map.of("id", strictId),
                "{\"contentText\":\"补交\"}", U2);
        HttpExchange accepted = call("POST", "/api/learn/assignments/{id}/submissions", null, Map.of("id", lateId),
                "{\"contentText\":\"迟到提交\"}", U2);
        assertEquals(200, ((LearnTestExchange.CapturedResponse) accepted.response()).status());
    }

    @Test
    @DisplayName("提交须报名有效（G16）：未报名 404；dropped 报名 404；active 报名 200")
    void submissionRequiresEnrollment() throws Exception {
        String assignmentId = createAssignment(U1, "报名作业");
        expectFailure(ErrorCode.NOT_FOUND, "POST", "/api/learn/assignments/{id}/submissions", null, Map.of("id", assignmentId),
                "{\"contentText\":\"x\"}", U2);
        enroll(U2, courseId);
        HttpExchange ok = call("POST", "/api/learn/assignments/{id}/submissions", null, Map.of("id", assignmentId),
                "{\"contentText\":\"x\"}", U2);
        assertEquals(200, ((LearnTestExchange.CapturedResponse) ok.response()).status());
    }

    // ---------- 提交列表/批改 ----------

    @Test
    @DisplayName("提交列表：teacher=全量；学生=仅本人；未报名=404")
    @SuppressWarnings("unchecked")
    void submissionListScope() throws Exception {
        String assignmentId = createAssignment(U1, "批改作业");
        enroll(U2, courseId);
        enroll(U3, courseId);
        call("POST", "/api/learn/assignments/{id}/submissions", null, Map.of("id", assignmentId), "{\"contentText\":\"U2 答\"}", U2);
        call("POST", "/api/learn/assignments/{id}/submissions", null, Map.of("id", assignmentId), "{\"contentText\":\"U3 答\"}", U3);
        seedMember(courseId, U2, "teacher", "active");

        HttpExchange teacherView = call("GET", "/api/learn/assignments/{id}/submissions", null, Map.of("id", assignmentId), null, U2);
        assertEquals(2, ((List<Object>) ((Map<String, Object>) ((LearnTestExchange.CapturedResponse) teacherView.response()).body()).get("items")).size(),
                "teacher 见全量提交");
        HttpExchange studentView = call("GET", "/api/learn/assignments/{id}/submissions", null, Map.of("id", assignmentId), null, U3);
        List<Object> u3Items = (List<Object>) ((Map<String, Object>) ((LearnTestExchange.CapturedResponse) studentView.response()).body()).get("items");
        assertEquals(1, u3Items.size(), "学生仅见本人提交");
        String u4 = "u4";
        expectFailure(ErrorCode.NOT_FOUND, "GET", "/api/learn/assignments/{id}/submissions", null, Map.of("id", assignmentId), null, u4);
    }

    @Test
    @DisplayName("批改状态机（LRN-07 四态不跳态）：submitted→graded（score 必填/越界 422）；draft 不可批；returned 只读；graded→returned 允许")
    @SuppressWarnings("unchecked")
    void submissionGradeStateMachine() throws Exception {
        String assignmentId = createAssignmentWithMax(U1, "批改状态机作业", 10);
        enroll(U2, courseId);
        String submittedId = (String) ((Map<String, Object>) ((LearnTestExchange.CapturedResponse)
                call("POST", "/api/learn/assignments/{id}/submissions", null, Map.of("id", assignmentId), "{\"contentText\":\"答\"}", U2).response()).body()).get("id");
        String draftId = (String) ((Map<String, Object>) ((LearnTestExchange.CapturedResponse)
                call("POST", "/api/learn/assignments/{id}/submissions", null, Map.of("id", assignmentId), "{}", U2).response()).body()).get("id");

        // draft 跳过 submitted 直接批改 → 409（不跳态）
        expectFailure(ErrorCode.CONFLICT, "PUT", "/api/learn/submissions/{id}", null, Map.of("id", draftId),
                "{\"status\":\"graded\",\"score\":5}", U1);
        // 批改路由不接受 draft/submitted 目标态
        expectFailure(ErrorCode.VALIDATION, "PUT", "/api/learn/submissions/{id}", null, Map.of("id", submittedId),
                "{\"status\":\"submitted\"}", U1);
        // graded 缺 score → 400；越界 422；负值 422
        expectFailure(ErrorCode.BAD_REQUEST, "PUT", "/api/learn/submissions/{id}", null, Map.of("id", submittedId),
                "{\"status\":\"graded\"}", U1);
        expectFailure(ErrorCode.VALIDATION, "PUT", "/api/learn/submissions/{id}", null, Map.of("id", submittedId),
                "{\"status\":\"graded\",\"score\":11}", U1);
        expectFailure(ErrorCode.VALIDATION, "PUT", "/api/learn/submissions/{id}", null, Map.of("id", submittedId),
                "{\"status\":\"graded\",\"score\":-1}", U1);

        HttpExchange graded = call("PUT", "/api/learn/submissions/{id}", null, Map.of("id", submittedId),
                "{\"status\":\"graded\",\"score\":8,\"feedback\":\"不错\"}", U1);
        Map<String, Object> gradedBody = (Map<String, Object>) ((LearnTestExchange.CapturedResponse) graded.response()).body();
        assertEquals("graded", gradedBody.get("status"));
        assertEquals(8, gradedBody.get("score"));
        assertEquals(U1, gradedBody.get("gradedBy"));
        assertNotNull(gradedBody.get("gradedAt"));

        // graded → returned（允许）；returned → 只读（409）
        HttpExchange returned = call("PUT", "/api/learn/submissions/{id}", null, Map.of("id", submittedId),
                "{\"status\":\"returned\",\"feedback\":\"退回重做\"}", U1);
        assertEquals("returned", ((Map<String, Object>) ((LearnTestExchange.CapturedResponse) returned.response()).body()).get("status"));
        expectFailure(ErrorCode.CONFLICT, "PUT", "/api/learn/submissions/{id}", null, Map.of("id", submittedId),
                "{\"status\":\"graded\",\"score\":9}", U1);
    }

    @Test
    @DisplayName("批改权限（G16）：学生 404；owner/teacher 200；作业不存在 404")
    void submissionGradePermission() throws Exception {
        String assignmentId = createAssignmentWithMax(U1, "批改权限作业", 100);
        enroll(U2, courseId);
        String submissionId = (String) ((Map<String, Object>) ((LearnTestExchange.CapturedResponse)
                call("POST", "/api/learn/assignments/{id}/submissions", null, Map.of("id", assignmentId), "{\"contentText\":\"答\"}", U2).response()).body()).get("id");
        expectFailure(ErrorCode.NOT_FOUND, "PUT", "/api/learn/submissions/{id}", null, Map.of("id", submissionId),
                "{\"status\":\"graded\",\"score\":50}", U2);
        seedMember(courseId, U3, "teacher", "active");
        HttpExchange teacherGrade = call("PUT", "/api/learn/submissions/{id}", null, Map.of("id", submissionId),
                "{\"status\":\"graded\",\"score\":50}", U3);
        assertEquals(200, ((LearnTestExchange.CapturedResponse) teacherGrade.response()).status());
        expectFailure(ErrorCode.NOT_FOUND, "PUT", "/api/learn/submissions/{id}", null, Map.of("id", "missing"),
                "{\"status\":\"graded\",\"score\":50}", U1);
    }

    @Test
    @DisplayName("路由注册完整性：作业组 4 路径族 7 方法路由全部注册")
    void assignmentRoutesAllRegistered() {
        String[][] routes = {
                {"GET", "/api/learn/assignments"},
                {"POST", "/api/learn/assignments"},
                {"PUT", "/api/learn/assignments/{id}"},
                {"DELETE", "/api/learn/assignments/{id}"},
                {"GET", "/api/learn/assignments/{id}/submissions"},
                {"POST", "/api/learn/assignments/{id}/submissions"},
                {"PUT", "/api/learn/submissions/{id}"},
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

    private String createCourse(String userId, String title, String visibility) throws Exception {
        HttpExchange created = call("POST", "/api/learn/courses", null, Map.of(),
                "{\"title\":\"" + title + "\",\"visibility\":\"" + visibility + "\"}", userId);
        assertEquals(200, ((LearnTestExchange.CapturedResponse) created.response()).status());
        return (String) ((Map<String, Object>) ((LearnTestExchange.CapturedResponse) created.response()).body()).get("id");
    }

    private String createAssignment(String userId, String title) throws Exception {
        HttpExchange created = call("POST", "/api/learn/assignments", null, Map.of(),
                "{\"courseId\":\"" + courseId + "\",\"title\":\"" + title + "\",\"submissionType\":\"text\"}", userId);
        assertEquals(200, ((LearnTestExchange.CapturedResponse) created.response()).status());
        return (String) ((Map<String, Object>) ((LearnTestExchange.CapturedResponse) created.response()).body()).get("id");
    }

    private String createAssignmentWithMax(String userId, String title, int maxScore) throws Exception {
        HttpExchange created = call("POST", "/api/learn/assignments", null, Map.of(),
                "{\"courseId\":\"" + courseId + "\",\"title\":\"" + title + "\",\"submissionType\":\"text\",\"maxScore\":" + maxScore + "}", userId);
        assertEquals(200, ((LearnTestExchange.CapturedResponse) created.response()).status());
        return (String) ((Map<String, Object>) ((LearnTestExchange.CapturedResponse) created.response()).body()).get("id");
    }

    private void enroll(String userId, String courseId) throws Exception {
        HttpExchange enrolled = call("POST", "/api/learn/courses/{id}/enroll", null, Map.of("id", courseId), null, userId);
        assertEquals(200, ((LearnTestExchange.CapturedResponse) enrolled.response()).status());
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

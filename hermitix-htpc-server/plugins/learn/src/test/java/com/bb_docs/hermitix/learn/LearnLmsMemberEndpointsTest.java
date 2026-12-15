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
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.UUID;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

/** G6 LMS · B3 课程成员组端点 H2 实证（分册1 §3.2/§6 B3；LRN-18 指派语义）：owner 全权（G16 404）
 * +邀请校验（role/private/属主）+uk 幂等复活+角色状态变更+软删移除+成员→写权限闭环。 */
class LearnLmsMemberEndpointsTest {

    private static final String U1 = "u1";
    private static final String U2 = "u2";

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
        courseId = createCourse(U1, "成员课程", "family");
    }

    @AfterEach
    void tearDown() {
        if (data != null) {
            data.close();
        }
    }

    @Test
    @DisplayName("成员列表：owner 全权（含 invited/active/removed 管理视角）；非属主 404")
    @SuppressWarnings("unchecked")
    void memberListOwnerOnly() throws Exception {
        invite(U1, U2, "student");
        HttpExchange list = call("GET", "/api/learn/courses/{id}/members", null, Map.of("id", courseId), null, U1);
        assertEquals(200, ((LearnTestExchange.CapturedResponse) list.response()).status());
        Map<String, Object> body = (Map<String, Object>) ((LearnTestExchange.CapturedResponse) list.response()).body();
        assertEquals(Set.of("items", "limit", "offset"), body.keySet());
        assertEquals(1, ((List<Object>) body.get("items")).size());
        // 非属主（哪怕 teacher 成员）→ 404
        invite(U1, U2, "teacher");
        expectFailure(ErrorCode.NOT_FOUND, "GET", "/api/learn/courses/{id}/members", null, Map.of("id", courseId), null, U2);
    }

    @Test
    @DisplayName("邀请校验：userId/role 缺失 400；role=owner 或非法 422；邀请属主 409；private 课程不开放 409")
    void memberInviteValidation() throws Exception {
        expectFailure(ErrorCode.BAD_REQUEST, "POST", "/api/learn/courses/{id}/members", null, Map.of("id", courseId),
                "{\"role\":\"student\"}", U1);
        expectFailure(ErrorCode.BAD_REQUEST, "POST", "/api/learn/courses/{id}/members", null, Map.of("id", courseId),
                "{\"userId\":\"u2\"}", U1);
        expectFailure(ErrorCode.VALIDATION, "POST", "/api/learn/courses/{id}/members", null, Map.of("id", courseId),
                "{\"userId\":\"u2\",\"role\":\"owner\"}", U1);
        expectFailure(ErrorCode.VALIDATION, "POST", "/api/learn/courses/{id}/members", null, Map.of("id", courseId),
                "{\"userId\":\"u2\",\"role\":\"viewer\"}", U1);
        expectFailure(ErrorCode.CONFLICT, "POST", "/api/learn/courses/{id}/members", null, Map.of("id", courseId),
                "{\"userId\":\"" + U1 + "\",\"role\":\"student\"}", U1);
        String privateCourse = createCourse(U1, "私有成员课", "private");
        expectFailure(ErrorCode.CONFLICT, "POST", "/api/learn/courses/{id}/members", null, Map.of("id", privateCourse),
                "{\"userId\":\"u2\",\"role\":\"student\"}", U1);
    }

    @Test
    @DisplayName("邀请幂等（uk course_id+user_id）：重复邀请更新角色并 active；软删行复活（deleted_at 清空）")
    @SuppressWarnings("unchecked")
    void memberInviteIdempotentAndRevive() throws Exception {
        HttpExchange invited = call("POST", "/api/learn/courses/{id}/members", null, Map.of("id", courseId),
                "{\"userId\":\"u2\",\"role\":\"student\"}", U1);
        Map<String, Object> invitedBody = (Map<String, Object>) ((LearnTestExchange.CapturedResponse) invited.response()).body();
        assertEquals("active", invitedBody.get("status"));
        assertEquals("student", invitedBody.get("role"));
        String memberId = (String) invitedBody.get("id");

        // 重复邀请=更新角色并 active（幂等）
        HttpExchange again = call("POST", "/api/learn/courses/{id}/members", null, Map.of("id", courseId),
                "{\"userId\":\"u2\",\"role\":\"teacher\"}", U1);
        Map<String, Object> againBody = (Map<String, Object>) ((LearnTestExchange.CapturedResponse) again.response()).body();
        assertEquals(memberId, againBody.get("id"), "uk 幂等：同一成员行");
        assertEquals("teacher", againBody.get("role"));

        // 软删行复活
        call("DELETE", "/api/learn/course-members/{id}", null, Map.of("id", memberId), null, U1);
        CourseMember removedRow = data.mapper(CourseMemberMapper.class).findById(memberId);
        assertNotNull(removedRow.getDeletedAt());
        HttpExchange revived = call("POST", "/api/learn/courses/{id}/members", null, Map.of("id", courseId),
                "{\"userId\":\"u2\",\"role\":\"student\"}", U1);
        assertEquals("active", ((Map<String, Object>) ((LearnTestExchange.CapturedResponse) revived.response()).body()).get("status"));
        assertNull(data.mapper(CourseMemberMapper.class).findById(memberId).getDeletedAt(), "复活清空 deleted_at");
    }

    @Test
    @DisplayName("PUT 成员：角色/状态变更；rev 不一致 409；属主行角色保护 409")
    @SuppressWarnings("unchecked")
    void memberUpdateRevAndRole() throws Exception {
        String memberId = (String) ((Map<String, Object>) ((LearnTestExchange.CapturedResponse)
                call("POST", "/api/learn/courses/{id}/members", null, Map.of("id", courseId),
                        "{\"userId\":\"u2\",\"role\":\"student\"}", U1).response()).body()).get("id");
        HttpExchange ok = call("PUT", "/api/learn/course-members/{id}", null, Map.of("id", memberId),
                "{\"role\":\"teacher\",\"status\":\"active\"}", U1);
        Map<String, Object> body = (Map<String, Object>) ((LearnTestExchange.CapturedResponse) ok.response()).body();
        assertEquals("teacher", body.get("role"));
        assertEquals(1, body.get("rev"));

        // rev 从宽：带值不一致 → 409
        expectFailure(ErrorCode.CONFLICT, "PUT", "/api/learn/course-members/{id}", null, Map.of("id", memberId),
                "{\"role\":\"student\",\"rev\":0}", U1);

        // 属主行保护：种属主成员行 → PUT role → 409
        CourseMember ownerRow = new CourseMember();
        ownerRow.setId(UUID.randomUUID().toString());
        ownerRow.setCourseId(courseId);
        ownerRow.setUserId(U1);
        ownerRow.setRole("student");
        ownerRow.setStatus("active");
        ownerRow.setUpdatedAt(LocalDateTime.now());
        ownerRow.setRev(0);
        ownerRow.setDeletedAt(null);
        data.mapper(CourseMemberMapper.class).insert(ownerRow);
        expectFailure(ErrorCode.CONFLICT, "PUT", "/api/learn/course-members/{id}", null, Map.of("id", ownerRow.getId()),
                "{\"role\":\"teacher\"}", U1);
    }

    @Test
    @DisplayName("DELETE 成员=软删（LRN-18 撤销：列表消失、历史保留）；属主不可移除 409")
    void memberRemoveSoftAndOwnerProtection() throws Exception {
        String memberId = (String) ((Map<String, Object>) ((LearnTestExchange.CapturedResponse)
                call("POST", "/api/learn/courses/{id}/members", null, Map.of("id", courseId),
                        "{\"userId\":\"u2\",\"role\":\"student\"}", U1).response()).body()).get("id");
        assertTrue(((LearnTestExchange.CapturedResponse)
                call("DELETE", "/api/learn/course-members/{id}", null, Map.of("id", memberId), null, U1).response()).isNoContent());
        CourseMember row = data.mapper(CourseMemberMapper.class).findById(memberId);
        assertNotNull(row.getDeletedAt(), "软删行保留（历史进度保留口径）");

        CourseMember ownerRow = new CourseMember();
        ownerRow.setId(UUID.randomUUID().toString());
        ownerRow.setCourseId(courseId);
        ownerRow.setUserId(U1);
        ownerRow.setRole("teacher");
        ownerRow.setStatus("active");
        ownerRow.setUpdatedAt(LocalDateTime.now());
        ownerRow.setRev(0);
        ownerRow.setDeletedAt(null);
        data.mapper(CourseMemberMapper.class).insert(ownerRow);
        expectFailure(ErrorCode.CONFLICT, "DELETE", "/api/learn/course-members/{id}", null, Map.of("id", ownerRow.getId()), null, U1);
    }

    @Test
    @DisplayName("成员→写权限闭环（LRN-18 指派语义）：邀请 teacher 后可创建作业/考试；移除后失去写权限（404）")
    @SuppressWarnings("unchecked")
    void memberTeacherAuthorizeLoop() throws Exception {
        String memberId = (String) ((Map<String, Object>) ((LearnTestExchange.CapturedResponse)
                call("POST", "/api/learn/courses/{id}/members", null, Map.of("id", courseId),
                        "{\"userId\":\"u2\",\"role\":\"teacher\"}", U1).response()).body()).get("id");
        HttpExchange assignment = call("POST", "/api/learn/assignments", null, Map.of(),
                "{\"courseId\":\"" + courseId + "\",\"title\":\"teacher 作业\",\"submissionType\":\"text\"}", U2);
        assertEquals(200, ((LearnTestExchange.CapturedResponse) assignment.response()).status());
        HttpExchange exam = call("POST", "/api/learn/exams", null, Map.of(),
                "{\"courseId\":\"" + courseId + "\",\"title\":\"teacher 考试\"}", U2);
        assertEquals(200, ((LearnTestExchange.CapturedResponse) exam.response()).status());

        call("DELETE", "/api/learn/course-members/{id}", null, Map.of("id", memberId), null, U1);
        expectFailure(ErrorCode.NOT_FOUND, "POST", "/api/learn/assignments", null, Map.of(),
                "{\"courseId\":\"" + courseId + "\",\"title\":\"移除后作业\",\"submissionType\":\"text\"}", U2);
    }

    @Test
    @DisplayName("路由注册完整性：课程成员组 2 路径族 4 方法路由全部注册")
    void memberRoutesAllRegistered() {
        String[][] routes = {
                {"GET", "/api/learn/courses/{id}/members"},
                {"POST", "/api/learn/courses/{id}/members"},
                {"PUT", "/api/learn/course-members/{id}"},
                {"DELETE", "/api/learn/course-members/{id}"},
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

    private String invite(String ownerUserId, String targetUserId, String role) throws Exception {
        HttpExchange invited = call("POST", "/api/learn/courses/{id}/members", null, Map.of("id", courseId),
                "{\"userId\":\"" + targetUserId + "\",\"role\":\"" + role + "\"}", ownerUserId);
        assertEquals(200, ((LearnTestExchange.CapturedResponse) invited.response()).status());
        return (String) ((Map<String, Object>) ((LearnTestExchange.CapturedResponse) invited.response()).body()).get("id");
    }
}

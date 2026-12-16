package com.bb_docs.hermitix.learn;

import com.bb_docs.hermitix.learn.mapper.AssignmentMapper;
import com.bb_docs.hermitix.learn.mapper.AttemptMapper;
import com.bb_docs.hermitix.learn.mapper.CourseMapper;
import com.bb_docs.hermitix.learn.mapper.EnrollmentMapper;
import com.bb_docs.hermitix.learn.mapper.ExamMapper;
import com.bb_docs.hermitix.learn.mapper.LearnMappers;
import com.bb_docs.hermitix.learn.mapper.LmsMappers;
import com.bb_docs.hermitix.learn.mapper.SubmissionMapper;
import com.bb_docs.hermitix.learn.model.Assignment;
import com.bb_docs.hermitix.learn.model.Attempt;
import com.bb_docs.hermitix.learn.model.Course;
import com.bb_docs.hermitix.learn.model.Enrollment;
import com.bb_docs.hermitix.learn.model.Exam;
import com.bb_docs.hermitix.learn.model.Submission;
import com.bb_docs.hermitix.learn.service.LearnGuard;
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
import java.util.UUID;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * LRN-09 实施批：成绩簿端点 GET /api/learn/gradebook 聚合 H2 集（卷3 LRN-09「记录/趋势/口径」）。
 *
 * <p>覆盖：默认最高口径聚合基线（作业最新版分+考试 bestScore+scoringCriteria 留痕）+ 同源双读差=0 断言
 * （作业/考试与 LRN-10 督导端点同函数调用值相等）+ 趋势按时间轴升序+窗口过滤 + 守护人隔离 G16
 * （admin 任意/守护人在管/越权 404 同形/儿童自查 404）+ childUserId 422 + from/to 422/缺省近 7 天 +
 * courseId 过滤（越在管集 404 同形）+ dropped 报名排除+软删课程排除 + totals 计数 + SPI 缺失防御
 * （fail-closed）+ 只读断言（无写路由）。</p>
 *
 * <p>治理面经 LearnTestParentalGovernance 桩（同 LRN-10 L2）；真实实现同源数据面（family_child 同表
 * 同查询）由 parental 模块 H2 覆盖，跨插件端到端=dev01 待验证项。聚合口径=默认最高+留痕（LMS §7.2#2
 * 未决，产品复核标注——不擅裁争议口径）。</p>
 */
class LearnLmsGradebookEndpointsTest {

    private static final String OWNER = "u1";
    private static final String KID = "kid1";
    private static final String GUARDIAN = "dad1";
    private static final String OTHER_GUARDIAN = "dad2";
    private static final String ADMIN = "root1";
    private static final String STRANGER = "u9";

    private LearnH2DataAccess data;
    private LearnTestRouter router;
    private LearnTestParentalGovernance governance;
    private LearnEndpoints.Ctx ctx;

    // 夹具 id（@BeforeEach 建）
    private String courseA;
    private String courseB;
    private String courseC;
    private String assignment1;
    private String assignment2;
    private String assignment3;
    private String exam1;
    private String exam2;

    @BeforeEach
    void setUp() {
        data = LearnH2DataAccess.start();
        data.migrate(List.of(LearnH2DataAccess.MIGRATION_LOCATION), LearnH2DataAccess.HISTORY_TABLE);
        data.registerMappers(LearnMappers.all());
        data.registerMappers(LmsMappers.all());
        governance = new LearnTestParentalGovernance();
        router = new LearnTestRouter();
        ctx = new LearnEndpoints.Ctx(data, new LearnTestAuthService(), null, governance);
        LmsSupervisionEndpoints.register(router, ctx);
        LmsGradebookEndpoints.register(router, ctx);
        seedFixtures();
    }

    @AfterEach
    void tearDown() {
        if (data != null) {
            data.close();
        }
    }

    // ---------- 聚合基线（默认最高口径+留痕） ----------

    @Test
    @DisplayName("聚合基线：scoringCriteria 留痕+作业最新版分+考试 bestScore+趋势升序+totals（admin 视角）")
    @SuppressWarnings("unchecked")
    void gradebookAggregationBaseline() throws Exception {
        String window = "&from=" + LocalDate.now().minusDays(30) + "&to=" + LocalDate.now();
        HttpExchange resp = call("GET", "/api/learn/gradebook", "childUserId=" + KID + window, ADMIN);
        assertEquals(200, status(resp));
        Map<String, Object> body = (Map<String, Object>) respBody(resp);
        assertEquals(Set.of("childUserId", "courseId", "from", "to", "scoringCriteria", "courses", "totals"),
                body.keySet(), "顶层键集（数据在 data 下；fe-fm 信封纪律）");
        assertEquals(KID, body.get("childUserId"));
        assertNull(body.get("courseId"), "courseId 未给=回显 null");
        assertEquals("highest", body.get("scoringCriteria"), "计分口径留痕（默认最高；LMS §7.2#2 产品复核标注）");

        // 课程集：仅 courseA（dropped 报名与软删课程排除；同督导口径）
        List<Map<String, Object>> courses = (List<Map<String, Object>>) body.get("courses");
        assertEquals(1, courses.size(), "dropped 报名与软删课程不得出现");
        Map<String, Object> course = courses.get(0);
        assertEquals(courseA, course.get("courseId"));
        assertEquals(Set.of("courseId", "title", "assignments", "exams", "trend"), course.keySet());

        // 作业：a1 graded 90（留痕 gradedAt）/a2 未交/a3 最新版 v2 draft（v1 graded 80 为历史版本）
        List<Map<String, Object>> assignments = (List<Map<String, Object>>) course.get("assignments");
        assertEquals(3, assignments.size());
        Map<String, Object> a1 = itemById(assignments, "assignmentId", assignment1);
        assertEquals("graded", a1.get("status"));
        assertEquals(90, a1.get("score"));
        assertEquals(100, a1.get("maxScore"));
        assertNotNull(a1.get("submittedAt"));
        assertNotNull(a1.get("gradedAt"), "批改时间留痕");
        Map<String, Object> a2 = itemById(assignments, "assignmentId", assignment2);
        assertEquals("not_submitted", a2.get("status"));
        assertNull(a2.get("score"));
        Map<String, Object> a3 = itemById(assignments, "assignmentId", assignment3);
        assertEquals("draft", a3.get("status"), "最新版=v2 draft（v1 graded 为历史版本——最新口径）");
        assertNull(a3.get("score"));

        // 考试：x1 bestScore=graded 最高 88（submitted 不计；3 尝试）；x2 无 graded=bestScore null
        List<Map<String, Object>> exams = (List<Map<String, Object>>) course.get("exams");
        assertEquals(2, exams.size());
        Map<String, Object> x1 = itemById(exams, "examId", exam1);
        assertEquals(88, x1.get("bestScore"));
        assertEquals(3, x1.get("attemptsCount"));
        assertNotNull(x1.get("gradedAt"), "最高分尝试的评分时间留痕");
        Map<String, Object> x2 = itemById(exams, "examId", exam2);
        assertNull(x2.get("bestScore"), "仅 submitted 尝试=bestScore null（graded 口径）");
        assertEquals(1, x2.get("attemptsCount"));
        assertNull(x2.get("gradedAt"));

        // 趋势：按时间轴升序（exam now-4d 70 → exam now-3d 88 → assignment now-2d 90；入库序被打乱）
        List<Map<String, Object>> trend = (List<Map<String, Object>>) course.get("trend");
        assertEquals(3, trend.size());
        assertEquals("exam", trend.get(0).get("kind"));
        assertEquals(70, trend.get(0).get("score"));
        assertEquals(1, trend.get(0).get("attemptNo"));
        assertEquals(exam1, trend.get(0).get("itemId"));
        assertEquals("exam", trend.get(1).get("kind"));
        assertEquals(88, trend.get(1).get("score"));
        assertEquals(2, trend.get(1).get("attemptNo"));
        assertEquals("assignment", trend.get(2).get("kind"));
        assertEquals(90, trend.get(2).get("score"));
        assertEquals(assignment1, trend.get(2).get("itemId"));
        assertNull(trend.get(2).get("attemptNo"), "作业趋势点无 attemptNo");
        for (int i = 1; i < trend.size(); i++) {
            assertTrue(String.valueOf(trend.get(i - 1).get("at")).compareTo(String.valueOf(trend.get(i).get("at"))) <= 0,
                    "趋势必须按时间轴升序（卷3 LRN-09）");
        }

        // totals：计数+均值（dropped 课程作业不计入——courseB 1 作业被排除）
        Map<String, Object> totals = (Map<String, Object>) body.get("totals");
        assertEquals(Set.of("assignments", "gradedAssignments", "exams", "gradedExams",
                "avgAssignmentScore", "avgExamBestScore"), totals.keySet());
        assertEquals(3, totals.get("assignments"));
        assertEquals(1, totals.get("gradedAssignments"));
        assertEquals(2, totals.get("exams"));
        assertEquals(1, totals.get("gradedExams"));
        assertEquals(90.0, ((Number) totals.get("avgAssignmentScore")).doubleValue(), 0.001);
        assertEquals(88.0, ((Number) totals.get("avgExamBestScore")).doubleValue(), 0.001);
    }

    // ---------- 同源双读差=0 ----------

    @Test
    @DisplayName("同源双读差=0（作业）：成绩簿作业项 == 督导端点作业项（同分组函数构造性同源）")
    @SuppressWarnings("unchecked")
    void assignmentsDoubleReadDiffZero() throws Exception {
        HttpExchange gb = call("GET", "/api/learn/gradebook", "childUserId=" + KID, ADMIN);
        HttpExchange sup = call("GET", "/api/learn/supervision", "childUserId=" + KID, ADMIN);
        assertEquals(200, status(gb));
        assertEquals(200, status(sup));
        List<Map<String, Object>> gbAssignments = firstCourseAssignments(gb);
        List<Map<String, Object>> supItems = (List<Map<String, Object>>)
                ((Map<String, Object>) ((Map<String, Object>) respBody(sup)).get("assignments")).get("items");
        for (Map<String, Object> gbItem : gbAssignments) {
            Map<String, Object> supItem = itemById(supItems, "assignmentId", String.valueOf(gbItem.get("assignmentId")));
            assertEquals(supItem.get("status"), gbItem.get("status"),
                    gbItem.get("assignmentId") + " status 双读差必须=0（同表同查询同分组函数）");
            assertEquals(supItem.get("score"), gbItem.get("score"),
                    gbItem.get("assignmentId") + " score 双读差必须=0");
            assertEquals(supItem.get("submittedAt"), gbItem.get("submittedAt"),
                    gbItem.get("assignmentId") + " submittedAt 双读差必须=0");
        }
    }

    @Test
    @DisplayName("同源双读差=0（考试）：成绩簿 bestScore == 督导端点 bestScore（同 bestGradedScore 函数）")
    @SuppressWarnings("unchecked")
    void examsDoubleReadDiffZero() throws Exception {
        HttpExchange gb = call("GET", "/api/learn/gradebook", "childUserId=" + KID, ADMIN);
        HttpExchange sup = call("GET", "/api/learn/supervision", "childUserId=" + KID, ADMIN);
        assertEquals(200, status(gb));
        assertEquals(200, status(sup));
        List<Map<String, Object>> gbExams = firstCourseExams(gb);
        List<Map<String, Object>> supItems = (List<Map<String, Object>>)
                ((Map<String, Object>) ((Map<String, Object>) respBody(sup)).get("exams")).get("items");
        for (Map<String, Object> gbItem : gbExams) {
            Map<String, Object> supItem = itemById(supItems, "examId", String.valueOf(gbItem.get("examId")));
            assertEquals(supItem.get("bestScore"), gbItem.get("bestScore"),
                    gbItem.get("examId") + " bestScore 双读差必须=0（LmsSupport.bestGradedScore 同函数调用）");
        }
    }

    // ---------- 趋势窗口 ----------

    @Test
    @DisplayName("趋势窗口：缺省近 7 天含当日 3 点全入；窄窗 from=now-3d 仅 2 点；当日窗 0 点")
    @SuppressWarnings("unchecked")
    void trendWindowFiltering() throws Exception {
        // 缺省近 7 天：事件 now-4d/now-3d/now-2d 全入窗
        HttpExchange defaults = call("GET", "/api/learn/gradebook", "childUserId=" + KID, ADMIN);
        assertEquals(3, firstCourseTrend(defaults).size());
        Map<String, Object> body = bodyMap(defaults);
        assertEquals(LocalDate.now().minusDays(6).toString(), body.get("from"), "from 缺省=近 7 天含当日");
        assertEquals(LocalDate.now().toString(), body.get("to"));
        // 窄窗 from=now-3d：exam now-4d 出窗，仅 exam now-3d + assignment now-2d
        HttpExchange narrow = call("GET", "/api/learn/gradebook",
                "childUserId=" + KID + "&from=" + LocalDate.now().minusDays(3) + "&to=" + LocalDate.now(), ADMIN);
        List<Map<String, Object>> narrowTrend = firstCourseTrend(narrow);
        assertEquals(2, narrowTrend.size(), "窗口外趋势点不得出现");
        assertEquals(88, narrowTrend.get(0).get("score"));
        assertEquals(90, narrowTrend.get(1).get("score"));
        // 当日窗：0 点（作业/考试聚合仍为现状——聚合不设窗口，同督导口径）
        HttpExchange todayOnly = call("GET", "/api/learn/gradebook",
                "childUserId=" + KID + "&from=" + LocalDate.now() + "&to=" + LocalDate.now(), ADMIN);
        assertEquals(0, firstCourseTrend(todayOnly).size());
        assertEquals(3, firstCourseAssignments(todayOnly).size(), "聚合为现状不设窗口（from/to 仅约束时序）");
    }

    // ---------- G16 守护人隔离 ----------

    @Test
    @DisplayName("G16 范围=授权即 scope：admin 任意儿童/守护人在管/越权 404 同形不泄露/儿童自查 404")
    @SuppressWarnings("unchecked")
    void guardianScopeIsolation() throws Exception {
        // admin=任意儿童（含无治理行儿童→空课程集 200）
        HttpExchange adminAny = call("GET", "/api/learn/gradebook", "childUserId=ghost-child", ADMIN);
        assertEquals(200, status(adminAny));
        assertEquals(0, ((List<Object>) bodyMap(adminAny).get("courses")).size());
        // 守护人=在管儿童
        assertEquals(200, status(call("GET", "/api/learn/gradebook", "childUserId=" + KID, GUARDIAN)));
        // 其余=404 不泄露：非关联守护人/普通用户/儿童自查，消息同形
        ApiException otherGuardian = expectFailure(ErrorCode.NOT_FOUND, "GET", "/api/learn/gradebook",
                "childUserId=" + KID, OTHER_GUARDIAN);
        ApiException stranger = expectFailure(ErrorCode.NOT_FOUND, "GET", "/api/learn/gradebook",
                "childUserId=" + KID, STRANGER);
        ApiException selfQuery = expectFailure(ErrorCode.NOT_FOUND, "GET", "/api/learn/gradebook",
                "childUserId=" + KID, KID);
        ApiException ghost = expectFailure(ErrorCode.NOT_FOUND, "GET", "/api/learn/gradebook",
                "childUserId=ghost-child", STRANGER);
        for (ApiException failure : List.of(otherGuardian, stranger, selfQuery, ghost)) {
            assertTrue(failure.getMessage().startsWith("儿童不存在"),
                    "404 消息必须同形（G16 不泄露存在性）: " + failure.getMessage());
        }
        assertEquals(otherGuardian.getMessage().replace(KID, ""), stranger.getMessage().replace(KID, ""),
                "越权与无关儿童 404 模板同形");
    }

    // ---------- 入参校验 ----------

    @Test
    @DisplayName("入参校验：childUserId 缺失/空白 422；from>to 422；非法日期 422；缺省近 7 天含当日")
    void queryParameterValidation() throws Exception {
        ApiException missing = expectFailure(ErrorCode.VALIDATION, "GET", "/api/learn/gradebook", null, ADMIN);
        assertEquals("缺少 childUserId", missing.getMessage());
        ApiException blank = expectFailure(ErrorCode.VALIDATION, "GET", "/api/learn/gradebook",
                "childUserId=%20%20", ADMIN);
        assertEquals("缺少 childUserId", blank.getMessage());
        ApiException reversed = expectFailure(ErrorCode.VALIDATION, "GET", "/api/learn/gradebook",
                "childUserId=" + KID + "&from=2026-12-16&to=2026-12-10", ADMIN);
        assertEquals("from 不得晚于 to", reversed.getMessage());
        ApiException malformed = expectFailure(ErrorCode.VALIDATION, "GET", "/api/learn/gradebook",
                "childUserId=" + KID + "&from=2026-13-99", ADMIN);
        assertTrue(malformed.getMessage().contains("ISO 日期"), malformed.getMessage());
    }

    @Test
    @DisplayName("courseId 过滤：在管课程命中单课程；越在管集（未报名/dropped/软删）404 同形")
    @SuppressWarnings("unchecked")
    void courseIdFilterScope() throws Exception {
        HttpExchange filtered = call("GET", "/api/learn/gradebook",
                "childUserId=" + KID + "&courseId=" + courseA, ADMIN);
        assertEquals(200, status(filtered));
        Map<String, Object> body = bodyMap(filtered);
        assertEquals(courseA, body.get("courseId"), "courseId 回显");
        assertEquals(1, ((List<Object>) body.get("courses")).size());
        // 越在管集=404 同形（dropped 报名/dropped 课程作业挂不上/软删课程/未知课程）
        ApiException dropped = expectFailure(ErrorCode.NOT_FOUND, "GET", "/api/learn/gradebook",
                "childUserId=" + KID + "&courseId=" + courseB, ADMIN);
        ApiException softDeleted = expectFailure(ErrorCode.NOT_FOUND, "GET", "/api/learn/gradebook",
                "childUserId=" + KID + "&courseId=" + courseC, ADMIN);
        ApiException unknown = expectFailure(ErrorCode.NOT_FOUND, "GET", "/api/learn/gradebook",
                "childUserId=" + KID + "&courseId=ghost-course", ADMIN);
        for (ApiException failure : List.of(dropped, softDeleted, unknown)) {
            assertTrue(failure.getMessage().startsWith("课程不存在"),
                    "越在管课程 404 消息同形: " + failure.getMessage());
        }
    }

    // ---------- 防御与只读 ----------

    @Test
    @DisplayName("SPI 缺失防御：parental=null（测试三参 Ctx）→ INTERNAL 拒绝（fail-closed；503 偏差披露见类注）")
    void spiMissingRefuses() throws Exception {
        LearnTestRouter bareRouter = new LearnTestRouter();
        LearnEndpoints.Ctx bareCtx = new LearnEndpoints.Ctx(data, new LearnTestAuthService(), null);
        LmsGradebookEndpoints.register(bareRouter, bareCtx);
        LearnTestRouter.Route route = bareRouter.route("GET", "/api/learn/gradebook");
        assertNotNull(route);
        LearnTestExchange exchange = new LearnTestExchange("GET", "/api/learn/gradebook",
                "childUserId=" + KID, Map.of(), null);
        exchange.attr(LearnGuard.PRINCIPAL_ATTR, principal(ADMIN, Set.of("admin")));
        ApiException failure = assertThrows(ApiException.class, () -> route.handler().handle(exchange));
        assertEquals(ErrorCode.INTERNAL, failure.code(), "scope 无法判定则不放行成绩数据（fail-closed）");
    }

    @Test
    @DisplayName("只读断言：/api/learn/gradebook 仅 GET 唯一路由（家长不能代改孩子成绩，卷3:87）")
    void gradebookIsReadOnly() {
        List<LearnTestRouter.Route> gradebookRoutes = router.routes().stream()
                .filter(route -> route.path().startsWith("/api/learn/gradebook"))
                .toList();
        assertEquals(1, gradebookRoutes.size());
        assertEquals("GET", gradebookRoutes.get(0).method());
    }

    // ---------- 夹具 ----------

    private void seedFixtures() {
        LocalDateTime now = LocalDateTime.now();
        // courseA：published/family + KID active 报名（唯一在管课程）
        courseA = insertCourse("c-a", OWNER, "数学课", "published", "family");
        String enrollmentA = insertEnrollment(courseA, KID, "active");
        // 作业：a1 最新版 graded 90（gradedAt now-2d）；a2 无提交；a3 v1 graded 80（now-6d）+ v2 draft（最新）
        assignment1 = insertAssignment(courseA, "作业一", now.plusDays(7), 100);
        insertSubmission(assignment1, enrollmentA, KID, 1, "graded", 90, now.minusDays(2), now.minusDays(2), null);
        assignment2 = insertAssignment(courseA, "作业二", now.minusDays(1), 100);
        assignment3 = insertAssignment(courseA, "作业三", now.minusDays(1), 100);
        insertSubmission(assignment3, enrollmentA, KID, 1, "graded", 80, now.minusDays(6), now.minusDays(6), null);
        insertSubmission(assignment3, enrollmentA, KID, 2, "draft", null, null, null, null);
        // 考试：x1 三尝试（graded 70 now-4d / graded 88 now-3d / submitted →bestScore 88）；x2 仅 submitted
        exam1 = insertExam(courseA, "考试一", 100);
        insertAttempt(exam1, KID, 1, "graded", 70, now.minusDays(4), now.minusDays(4));
        insertAttempt(exam1, KID, 2, "graded", 88, now.minusDays(3), now.minusDays(3));
        insertAttempt(exam1, KID, 3, "submitted", null, now.minusDays(2), now.minusDays(2));
        exam2 = insertExam(courseA, "考试二", 100);
        insertAttempt(exam2, KID, 1, "submitted", null, now.minusDays(1), now.minusDays(1));
        // courseB：dropped 报名（整课排除；含 1 作业验证 totals 不计入）
        courseB = insertCourse("c-b", OWNER, "退课", "published", "family");
        insertEnrollment(courseB, KID, "dropped");
        insertAssignment(courseB, "退课作业", now.plusDays(7), 100);
        // courseC：active 报名但课程软删（整课排除）
        courseC = insertCourse("c-c", OWNER, "已删课", "published", "family");
        insertEnrollment(courseC, KID, "active");
        softDeleteCourse(courseC, now);
        // 治理面：守护链接（GUARDIAN 在管 KID）
        governance.link(GUARDIAN, KID);
    }

    private String insertCourse(String id, String ownerUserId, String title, String status, String visibility) {
        Course course = new Course();
        course.setId(id);
        course.setOwnerUserId(ownerUserId);
        course.setTitle(title);
        course.setStatus(status);
        course.setVisibility(visibility);
        course.setCreatedAt(LocalDateTime.now());
        course.setUpdatedAt(LocalDateTime.now());
        course.setRev(0);
        course.setDeletedAt(null);
        data.mapper(CourseMapper.class).insert(course);
        return id;
    }

    private void softDeleteCourse(String id, LocalDateTime now) {
        Course course = data.mapper(CourseMapper.class).findById(id);
        assertNotNull(course);
        course.setDeletedAt(now);
        data.mapper(CourseMapper.class).update(course);
    }

    private String insertEnrollment(String courseId, String userId, String status) {
        Enrollment enrollment = new Enrollment();
        enrollment.setId(UUID.randomUUID().toString());
        enrollment.setCourseId(courseId);
        enrollment.setUserId(userId);
        enrollment.setStatus(status);
        enrollment.setEnrolledAt(LocalDateTime.now());
        enrollment.setUpdatedAt(LocalDateTime.now());
        enrollment.setRev(0);
        data.mapper(EnrollmentMapper.class).insert(enrollment);
        return enrollment.getId();
    }

    private String insertAssignment(String courseId, String title, LocalDateTime dueAt, Integer maxScore) {
        Assignment assignment = new Assignment();
        assignment.setId(UUID.randomUUID().toString());
        assignment.setCourseId(courseId);
        assignment.setTitle(title);
        assignment.setSubmissionType("text");
        assignment.setDueAt(dueAt);
        assignment.setMaxScore(maxScore);
        assignment.setAllowLate(0);
        assignment.setUpdatedAt(LocalDateTime.now());
        assignment.setRev(0);
        data.mapper(AssignmentMapper.class).insert(assignment);
        return assignment.getId();
    }

    private void insertSubmission(String assignmentId, String enrollmentId, String userId, int version, String status,
                                 Integer score, LocalDateTime submittedAt, LocalDateTime gradedAt,
                                 LocalDateTime deletedAt) {
        Submission submission = new Submission();
        submission.setId(UUID.randomUUID().toString());
        submission.setAssignmentId(assignmentId);
        submission.setEnrollmentId(enrollmentId);
        submission.setUserId(userId);
        submission.setVersion(version);
        submission.setStatus(status);
        submission.setScore(score);
        submission.setSubmittedAt(submittedAt);
        submission.setGradedAt(gradedAt);
        submission.setUpdatedAt(LocalDateTime.now());
        submission.setRev(0);
        submission.setDeletedAt(deletedAt);
        data.mapper(SubmissionMapper.class).insert(submission);
    }

    private String insertExam(String courseId, String title, Integer maxScore) {
        Exam exam = new Exam();
        exam.setId(UUID.randomUUID().toString());
        exam.setCourseId(courseId);
        exam.setTitle(title);
        exam.setMaxScore(maxScore);
        exam.setAttemptsAllowed(3);
        exam.setShuffleQuestions(0);
        exam.setUpdatedAt(LocalDateTime.now());
        exam.setRev(0);
        data.mapper(ExamMapper.class).insert(exam);
        return exam.getId();
    }

    /** 尝试行（gradedAt 显式=评分写入时间 updatedAt 建模；LmsAttemptEndpoints 评分写 updatedAt=now）。 */
    private void insertAttempt(String examId, String userId, int attemptNo, String status, Integer score,
                               LocalDateTime submittedAt, LocalDateTime gradedAt) {
        Attempt attempt = new Attempt();
        attempt.setId(UUID.randomUUID().toString());
        attempt.setExamId(examId);
        attempt.setUserId(userId);
        attempt.setAttemptNo(attemptNo);
        attempt.setStatus(status);
        attempt.setStartedAt(submittedAt.minusMinutes(30));
        attempt.setSubmittedAt(submittedAt);
        attempt.setScore(score);
        attempt.setUpdatedAt(gradedAt);
        attempt.setRev(0);
        data.mapper(AttemptMapper.class).insert(attempt);
    }

    // ---------- 调用/断言工具 ----------

    private HttpExchange call(String method, String template, String query, String asUser) throws Exception {
        // ADMIN 用户自动携带 admin 角色（其余用户无角色=守护人/普通用户面）
        return call(method, template, query, asUser, ADMIN.equals(asUser) ? Set.of("admin") : Set.of());
    }

    private HttpExchange call(String method, String template, String query, String asUser, Set<String> roles)
            throws Exception {
        LearnTestRouter.Route route = router.route(method, template);
        assertNotNull(route, "路由必须注册: " + method + " " + template);
        LearnTestExchange exchange = new LearnTestExchange(method, template, query, Map.of(), null);
        exchange.attr(LearnGuard.PRINCIPAL_ATTR, principal(asUser, roles));
        route.handler().handle(exchange);
        return exchange;
    }

    private ApiException expectFailure(ErrorCode code, String method, String template, String query, String asUser)
            throws Exception {
        LearnTestRouter.Route route = router.route(method, template);
        assertNotNull(route, "路由必须注册: " + method + " " + template);
        LearnTestExchange exchange = new LearnTestExchange(method, template, query, Map.of(), null);
        exchange.attr(LearnGuard.PRINCIPAL_ATTR,
                principal(asUser, ADMIN.equals(asUser) ? Set.of("admin") : Set.of()));
        ApiException failure = assertThrows(ApiException.class, () -> route.handler().handle(exchange));
        assertEquals(code, failure.code());
        assertEquals(code.status(), failure.httpStatus());
        return failure;
    }

    private static Principal principal(String userId, Set<String> roles) {
        return new Principal(userId, userId, roles, Set.of(), "test-device");
    }

    private int status(HttpExchange exchange) {
        return ((LearnTestExchange.CapturedResponse) exchange.response()).status();
    }

    private Object respBody(HttpExchange exchange) {
        return ((LearnTestExchange.CapturedResponse) exchange.response()).body();
    }

    @SuppressWarnings("unchecked")
    private Map<String, Object> bodyMap(HttpExchange exchange) {
        return (Map<String, Object>) respBody(exchange);
    }

    @SuppressWarnings("unchecked")
    private List<Map<String, Object>> firstCourseAssignments(HttpExchange exchange) {
        List<Map<String, Object>> courses = (List<Map<String, Object>>) bodyMap(exchange).get("courses");
        assertEquals(1, courses.size());
        return (List<Map<String, Object>>) courses.get(0).get("assignments");
    }

    @SuppressWarnings("unchecked")
    private List<Map<String, Object>> firstCourseExams(HttpExchange exchange) {
        List<Map<String, Object>> courses = (List<Map<String, Object>>) bodyMap(exchange).get("courses");
        assertEquals(1, courses.size());
        return (List<Map<String, Object>>) courses.get(0).get("exams");
    }

    @SuppressWarnings("unchecked")
    private List<Map<String, Object>> firstCourseTrend(HttpExchange exchange) {
        List<Map<String, Object>> courses = (List<Map<String, Object>>) bodyMap(exchange).get("courses");
        assertEquals(1, courses.size());
        return (List<Map<String, Object>>) courses.get(0).get("trend");
    }

    private static Map<String, Object> itemById(List<Map<String, Object>> items, String key, String id) {
        return items.stream().filter(item -> id.equals(item.get(key))).findFirst().orElseThrow();
    }
}

package com.bb_docs.hermitix.learn;

import com.bb_docs.hermitix.learn.mapper.AssignmentMapper;
import com.bb_docs.hermitix.learn.mapper.AttemptMapper;
import com.bb_docs.hermitix.learn.mapper.CourseMapper;
import com.bb_docs.hermitix.learn.mapper.CourseMemberMapper;
import com.bb_docs.hermitix.learn.mapper.EnrollmentMapper;
import com.bb_docs.hermitix.learn.mapper.ExamMapper;
import com.bb_docs.hermitix.learn.mapper.LessonMapper;
import com.bb_docs.hermitix.learn.mapper.LessonProgressMapper;
import com.bb_docs.hermitix.learn.mapper.LearnMappers;
import com.bb_docs.hermitix.learn.mapper.LmsMappers;
import com.bb_docs.hermitix.learn.mapper.SubmissionMapper;
import com.bb_docs.hermitix.learn.model.Assignment;
import com.bb_docs.hermitix.learn.model.Attempt;
import com.bb_docs.hermitix.learn.model.Course;
import com.bb_docs.hermitix.learn.model.CourseMember;
import com.bb_docs.hermitix.learn.model.Enrollment;
import com.bb_docs.hermitix.learn.model.Exam;
import com.bb_docs.hermitix.learn.model.Lesson;
import com.bb_docs.hermitix.learn.model.LessonProgress;
import com.bb_docs.hermitix.learn.model.Submission;
import com.bb_docs.hermitix.learn.service.LearnGuard;
import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import com.bb_docs.hermitix.server.api.http.HttpExchange;
import com.bb_docs.hermitix.server.api.security.Principal;
import com.bb_docs.hermitix.server.api.spi.DomainUsageDaily;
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
 * LRN-10 实施批（L2）：督导端点 GET /api/learn/supervision 四口径聚合 H2 集（分册2 §6 L2 验证口径）。
 *
 * <p>覆盖：四口径聚合基线（时长/课时/作业/考试）+ 同源双读差=0 断言（课时与课程列表 completedLessons
 * 共享 helper 同源；时长与 parental usage 同表同查询口径经 SPI listDomainUsage 域过滤镜像）+ 守护人隔离
 * G16（admin 任意/守护人在管/越权 404 同形/儿童自查 404）+ childUserId 422 + from/to 422/缺省近 7 天 +
 * 逾期标红（SC-L06 步6：dueAt<now ∧ 无非 draft 提交；draft 不计、历史 graded 计）+ dropped 报名排除 +
 * 软删课程/提交排除 + bestScore=graded 最高口径 + SPI 缺失防御（fail-closed）+ 只读断言（无写路由）。</p>
 *
 * <p>治理面经 LearnTestParentalGovernance 桩（L2 扩展：link/usage 建模）；真实实现同源数据面（family_child/
 * parental_usage_daily 同表同查询）由 parental 模块 H2 覆盖，跨插件端到端=dev01 待验证项。</p>
 */
class LearnLmsSupervisionEndpointsTest {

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
    private String enrollmentA;
    private String lesson1;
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
        LmsCourseEndpoints.register(router, ctx);
        LmsSupervisionEndpoints.register(router, ctx);
        seedFixtures();
    }

    @AfterEach
    void tearDown() {
        if (data != null) {
            data.close();
        }
    }

    // ---------- 四口径聚合基线 ----------

    @Test
    @DisplayName("四口径聚合基线：时长/课时/作业/考试全形状（admin 视角；信封=data 下；camelCase）")
    @SuppressWarnings("unchecked")
    void fourCaliberAggregationBaseline() throws Exception {
        HttpExchange resp = call("GET", "/api/learn/supervision", "childUserId=" + KID, ADMIN);
        assertEquals(200, status(resp));
        Map<String, Object> body = (Map<String, Object>) respBody(resp);
        assertEquals(Set.of("childUserId", "from", "to", "usage", "lessons", "assignments", "exams"),
                body.keySet(), "顶层键集（数据在 data 下；fe-fm 信封纪律）");
        assertEquals(KID, body.get("childUserId"));
        LocalDate today = LocalDate.now();
        assertEquals(today.minusDays(6).toString(), body.get("from"), "from 缺省=近 7 天含当日");
        assertEquals(today.toString(), body.get("to"));

        // 口径①时长：learn 域行（media 行与窗口外行排除；按日期升序）
        Map<String, Object> usage = (Map<String, Object>) body.get("usage");
        assertEquals(Set.of("totalSeconds", "days"), usage.keySet());
        assertEquals(900L, ((Number) usage.get("totalSeconds")).longValue(), "600+300（media 120 与窗口外 999 排除）");
        List<Map<String, Object>> days = (List<Map<String, Object>>) usage.get("days");
        assertEquals(2, days.size());
        assertEquals(today.minusDays(1).toString(), days.get(0).get("date"));
        assertEquals(300, days.get(0).get("seconds"));
        assertEquals(today.toString(), days.get(1).get("date"));
        assertEquals(600, days.get(1).get("seconds"));

        // 口径②课时：仅 courseA（dropped 排除/软删课程排除）；1/2 完成=50%
        Map<String, Object> lessons = (Map<String, Object>) body.get("lessons");
        List<Map<String, Object>> lessonItems = (List<Map<String, Object>>) lessons.get("items");
        assertEquals(1, lessonItems.size(), "dropped 报名与软删课程不得出现");
        Map<String, Object> lessonItem = lessonItems.get(0);
        assertEquals(courseA, lessonItem.get("courseId"));
        assertEquals(2, lessonItem.get("totalLessons"));
        assertEquals(1, lessonItem.get("completedLessons"));
        assertEquals(50, lessonItem.get("progressPercent"));
        assertEquals(1, lessons.get("totalCompleted"));

        // 口径③作业：a1 submitted 未逾期/a2 逾期未交/a3 最新 draft 但历史 graded=不逾期
        Map<String, Object> assignments = (Map<String, Object>) body.get("assignments");
        List<Map<String, Object>> items = (List<Map<String, Object>>) assignments.get("items");
        assertEquals(3, items.size());
        Map<String, Object> a1 = itemByAssignment(items, assignment1);
        assertEquals("submitted", a1.get("status"));
        assertEquals(false, a1.get("overdue"));
        assertNull(a1.get("score"));
        assertEquals(100, a1.get("maxScore"));
        assertNotNull(a1.get("submittedAt"));
        Map<String, Object> a2 = itemByAssignment(items, assignment2);
        assertEquals("not_submitted", a2.get("status"));
        assertEquals(true, a2.get("overdue"), "dueAt<now ∧ 无非 draft 提交=逾期标红（SC-L06 步6）");
        Map<String, Object> a3 = itemByAssignment(items, assignment3);
        assertEquals("draft", a3.get("status"), "最新版=v2 draft（v3 软删排除）");
        assertEquals(false, a3.get("overdue"), "历史 v1 graded=已交过（非 draft 提交存在）");
        Map<String, Object> counts = (Map<String, Object>) assignments.get("counts");
        assertEquals(1, counts.get("submitted"));
        assertEquals(0, counts.get("graded"));
        assertEquals(2, counts.get("notSubmitted"));
        assertEquals(1, counts.get("overdue"));

        // 口径④考试：x1 bestScore=graded 最高 88（submitted 不计）；x2 无 graded=bestScore null
        Map<String, Object> exams = (Map<String, Object>) body.get("exams");
        List<Map<String, Object>> examItems = (List<Map<String, Object>>) exams.get("items");
        assertEquals(2, examItems.size());
        Map<String, Object> x1 = examItems.stream().filter(x -> exam1.equals(x.get("examId"))).findFirst().orElseThrow();
        assertEquals(88, x1.get("bestScore"));
        List<Map<String, Object>> attempts = (List<Map<String, Object>>) x1.get("attempts");
        assertEquals(3, attempts.size());
        assertEquals(1, attempts.get(0).get("attemptNo"));
        assertEquals("submitted", attempts.get(0).get("status"));
        assertNull(attempts.get(0).get("score"));
        assertEquals(2, attempts.get(1).get("attemptNo"));
        assertEquals(88, attempts.get(1).get("score"));
        Map<String, Object> x2 = examItems.stream().filter(x -> exam2.equals(x.get("examId"))).findFirst().orElseThrow();
        assertNull(x2.get("bestScore"), "仅 submitted 尝试=bestScore null（graded 口径）");
        assertEquals(1, ((List<Object>) x2.get("attempts")).size());
    }

    // ---------- 同源双读差=0 ----------

    @Test
    @DisplayName("同源双读差=0（课时）：督导 completedLessons == 课程列表 completedLessons（共享 helper 构造性同源）")
    @SuppressWarnings("unchecked")
    void lessonsDoubleReadDiffZero() throws Exception {
        // 儿童本人视角课程列表（LmsCourseEndpoints.listCourses 同 helper 路径）
        HttpExchange courseList = call("GET", "/api/learn/courses", null, KID);
        assertEquals(200, status(courseList));
        Map<String, Object> listBody = (Map<String, Object>) respBody(courseList);
        Map<String, Object> courseItem = ((List<Map<String, Object>>) listBody.get("items")).stream()
                .filter(x -> courseA.equals(x.get("id"))).findFirst().orElseThrow();
        int listCompleted = (Integer) courseItem.get("completedLessons");
        int listTotal = (Integer) courseItem.get("totalLessons");

        // 督导端点（admin 与守护人两视角）
        for (String asUser : List.of(ADMIN, GUARDIAN)) {
            HttpExchange sup = call("GET", "/api/learn/supervision", "childUserId=" + KID, asUser);
            assertEquals(200, status(sup));
            Map<String, Object> lessons = (Map<String, Object>) ((Map<String, Object>) respBody(sup)).get("lessons");
            Map<String, Object> item = ((List<Map<String, Object>>) lessons.get("items")).get(0);
            assertEquals(listCompleted, item.get("completedLessons"),
                    asUser + " 视角督导课时与课程列表差必须=0（同函数调用=构造性差 0）");
            assertEquals(listTotal, item.get("totalLessons"));
        }
        assertEquals(1, listCompleted, "夹具基线：l1 完成/l2 未完成");
    }

    @Test
    @DisplayName("同源双读差=0（时长）：督导 usage == SPI listDomainUsage(learn)（与 parental usage 同表同查询口径镜像）")
    void usageDoubleReadDiffZero() throws Exception {
        LocalDate from = LocalDate.now().minusDays(6);
        LocalDate to = LocalDate.now();
        List<DomainUsageDaily> expected = governance.listDomainUsage(KID, "learn", from, to);
        assertEquals(2, expected.size(), "夹具基线：learn 域窗口内 2 行（media/窗口外排除）");

        HttpExchange sup = call("GET", "/api/learn/supervision", "childUserId=" + KID, ADMIN);
        assertEquals(200, status(sup));
        @SuppressWarnings("unchecked")
        Map<String, Object> usage = (Map<String, Object>) ((Map<String, Object>) respBody(sup)).get("usage");
        assertEquals(expected.stream().mapToLong(DomainUsageDaily::seconds).sum(),
                ((Number) usage.get("totalSeconds")).longValue(), "totalSeconds == SPI 行和（同表同查询）");
        @SuppressWarnings("unchecked")
        List<Map<String, Object>> days = (List<Map<String, Object>>) usage.get("days");
        for (int i = 0; i < expected.size(); i++) {
            assertEquals(expected.get(i).date().toString(), days.get(i).get("date"));
            assertEquals(expected.get(i).seconds(), days.get(i).get("seconds"));
        }
        assertTrue(days.stream().noneMatch(d -> Integer.valueOf(120).equals(d.get("seconds"))),
                "media 域行不得出现（domain=learn 过滤，与 GET /api/parental/usage 同表同查询）");
    }

    // ---------- G16 守护人隔离 ----------

    @Test
    @DisplayName("G16 范围=授权即 scope：admin 任意儿童/守护人在管/越权 404 同形不泄露/儿童自查 404")
    void guardianScopeIsolation() throws Exception {
        // admin=任意儿童（含无治理行儿童→空面板 200）
        HttpExchange adminAny = call("GET", "/api/learn/supervision", "childUserId=ghost-child", ADMIN);
        assertEquals(200, status(adminAny));
        // 守护人=在管儿童
        assertEquals(200, status(call("GET", "/api/learn/supervision", "childUserId=" + KID, GUARDIAN)));
        // 其余=404 不泄露：非关联守护人/普通用户/儿童自查，消息同形
        ApiException otherGuardian = expectFailure(ErrorCode.NOT_FOUND, "GET", "/api/learn/supervision",
                "childUserId=" + KID, OTHER_GUARDIAN);
        ApiException stranger = expectFailure(ErrorCode.NOT_FOUND, "GET", "/api/learn/supervision",
                "childUserId=" + KID, STRANGER);
        ApiException selfQuery = expectFailure(ErrorCode.NOT_FOUND, "GET", "/api/learn/supervision",
                "childUserId=" + KID, KID);
        ApiException ghost = expectFailure(ErrorCode.NOT_FOUND, "GET", "/api/learn/supervision",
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
        ApiException missing = expectFailure(ErrorCode.VALIDATION, "GET", "/api/learn/supervision", null, ADMIN);
        assertEquals("缺少 childUserId", missing.getMessage());
        ApiException blank = expectFailure(ErrorCode.VALIDATION, "GET", "/api/learn/supervision",
                "childUserId=%20%20", ADMIN);
        assertEquals("缺少 childUserId", blank.getMessage());
        ApiException reversed = expectFailure(ErrorCode.VALIDATION, "GET", "/api/learn/supervision",
                "childUserId=" + KID + "&from=2026-12-16&to=2026-12-10", ADMIN);
        assertEquals("from 不得晚于 to", reversed.getMessage());
        ApiException malformed = expectFailure(ErrorCode.VALIDATION, "GET", "/api/learn/supervision",
                "childUserId=" + KID + "&from=2026-13-99", ADMIN);
        assertTrue(malformed.getMessage().contains("ISO 日期"), malformed.getMessage());
        // 缺省=近 7 天含当日（同 GET /api/parental/usage 先例）
        HttpExchange defaults = call("GET", "/api/learn/supervision", "childUserId=" + KID, ADMIN);
        assertEquals(200, status(defaults));
        Map<String, Object> body = bodyMap(defaults);
        assertEquals(LocalDate.now().minusDays(6).toString(), body.get("from"));
        assertEquals(LocalDate.now().toString(), body.get("to"));
    }

    // ---------- 防御与只读 ----------

    @Test
    @DisplayName("SPI 缺失防御：parental=null（测试三参 Ctx）→ INTERNAL 拒绝（fail-closed；503 偏差披露见类注）")
    void spiMissingRefuses() throws Exception {
        LearnTestRouter bareRouter = new LearnTestRouter();
        LearnEndpoints.Ctx bareCtx = new LearnEndpoints.Ctx(data, new LearnTestAuthService(), null);
        LmsSupervisionEndpoints.register(bareRouter, bareCtx);
        LearnTestRouter.Route route = bareRouter.route("GET", "/api/learn/supervision");
        assertNotNull(route);
        LearnTestExchange exchange = new LearnTestExchange("GET", "/api/learn/supervision",
                "childUserId=" + KID, Map.of(), null);
        exchange.attr(LearnGuard.PRINCIPAL_ATTR, principal(ADMIN, Set.of("admin")));
        ApiException failure = assertThrows(ApiException.class, () -> route.handler().handle(exchange));
        assertEquals(ErrorCode.INTERNAL, failure.code(), "scope 无法判定则不放行督导数据（fail-closed）");
    }

    @Test
    @DisplayName("只读断言：/api/learn/supervision 仅 GET 唯一路由（家长不能代改孩子进度，卷3:87）")
    void supervisionIsReadOnly() {
        List<LearnTestRouter.Route> supervisionRoutes = router.routes().stream()
                .filter(route -> route.path().startsWith("/api/learn/supervision"))
                .toList();
        assertEquals(1, supervisionRoutes.size());
        assertEquals("GET", supervisionRoutes.get(0).method());
    }

    // ---------- 夹具 ----------

    private void seedFixtures() {
        LocalDateTime now = LocalDateTime.now();
        // courseA：published/family；章节 1 + 课时 2（l1 完成/l2 未）
        courseA = insertCourse("c-a", OWNER, "数学课", "published", "family");
        String chapterA = insertChapter(courseA, "第一章", 0);
        lesson1 = insertLesson(chapterA, courseA, "课时一", 0);
        insertLesson(chapterA, courseA, "课时二", 1);
        enrollmentA = insertEnrollment(courseA, KID, "active");
        insertMember(courseA, KID);
        insertProgress(enrollmentA, lesson1, "completed", 100, now);
        // 作业：a1 未来截止+submitted；a2 已过截止未交（逾期）；a3 已过截止 v1 graded/v2 draft（历史已交=不逾期）
        assignment1 = insertAssignment(courseA, "作业一", now.plusDays(7), 100);
        insertSubmission(assignment1, enrollmentA, KID, 1, "submitted", null, now.minusDays(1), null);
        insertSubmission(assignment1, enrollmentA, KID, 2, "draft", null, null, now); // 软删 v2：最新版仍 v1
        assignment2 = insertAssignment(courseA, "作业二", now.minusDays(1), 100);
        assignment3 = insertAssignment(courseA, "作业三", now.minusDays(1), 100);
        insertSubmission(assignment3, enrollmentA, KID, 1, "graded", 90, now.minusDays(3), null);
        insertSubmission(assignment3, enrollmentA, KID, 2, "draft", null, null, null);
        insertSubmission(assignment3, enrollmentA, KID, 3, "draft", null, null, now); // 软删 v3：最新版仍 v2
        // 考试：x1 三尝试（submitted/graded 88/graded 75→bestScore 88）；x2 仅 submitted（bestScore null）
        exam1 = insertExam(courseA, "考试一", 100);
        insertAttempt(exam1, KID, 1, "submitted", null, now.minusHours(5));
        insertAttempt(exam1, KID, 2, "graded", 88, now.minusHours(4));
        insertAttempt(exam1, KID, 3, "graded", 75, now.minusHours(3));
        exam2 = insertExam(courseA, "考试二", 100);
        insertAttempt(exam2, KID, 1, "submitted", null, now.minusHours(2));
        // courseB：dropped 报名（整课排除）
        String courseB = insertCourse("c-b", OWNER, "退课", "published", "family");
        insertEnrollment(courseB, KID, "dropped");
        insertAssignment(courseB, "退课作业", now.plusDays(7), 100);
        // courseC：active 报名但课程软删（整课排除）
        String courseC = insertCourse("c-c", OWNER, "已删课", "published", "family");
        insertEnrollment(courseC, KID, "active");
        softDeleteCourse(courseC, now);
        // 治理面：守护链接 + usage 行（learn 窗口内 2 行 + media 1 行 + 窗口外 1 行）
        governance.link(GUARDIAN, KID);
        LocalDate today = LocalDate.now();
        governance.usage(KID, today, "learn", 600);
        governance.usage(KID, today.minusDays(1), "learn", 300);
        governance.usage(KID, today, "media", 120);
        governance.usage(KID, today.minusDays(30), "learn", 999);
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

    private String insertChapter(String courseId, String title, int sortIndex) {
        com.bb_docs.hermitix.learn.model.Chapter chapter = new com.bb_docs.hermitix.learn.model.Chapter();
        chapter.setId(UUID.randomUUID().toString());
        chapter.setCourseId(courseId);
        chapter.setTitle(title);
        chapter.setSortIndex(sortIndex);
        chapter.setUpdatedAt(LocalDateTime.now());
        chapter.setRev(0);
        data.mapper(com.bb_docs.hermitix.learn.mapper.ChapterMapper.class).insert(chapter);
        return chapter.getId();
    }

    private String insertLesson(String chapterId, String courseId, String title, int sortIndex) {
        Lesson lesson = new Lesson();
        lesson.setId(UUID.randomUUID().toString());
        lesson.setChapterId(chapterId);
        lesson.setCourseId(courseId);
        lesson.setTitle(title);
        lesson.setKind("reading");
        lesson.setSortIndex(sortIndex);
        lesson.setRequired(1);
        lesson.setUpdatedAt(LocalDateTime.now());
        lesson.setRev(0);
        data.mapper(LessonMapper.class).insert(lesson);
        return lesson.getId();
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

    private void insertMember(String courseId, String userId) {
        CourseMember member = new CourseMember();
        member.setId(UUID.randomUUID().toString());
        member.setCourseId(courseId);
        member.setUserId(userId);
        member.setRole("student");
        member.setStatus("active");
        member.setUpdatedAt(LocalDateTime.now());
        member.setRev(0);
        data.mapper(CourseMemberMapper.class).insert(member);
    }

    private void insertProgress(String enrollmentId, String lessonId, String status, int percent, LocalDateTime now) {
        LessonProgress progress = new LessonProgress();
        progress.setId(UUID.randomUUID().toString());
        progress.setEnrollmentId(enrollmentId);
        progress.setLessonId(lessonId);
        progress.setStatus(status);
        progress.setProgressPercent(percent);
        progress.setStartedAt(now);
        progress.setCompletedAt("completed".equals(status) ? now : null);
        progress.setUpdatedAt(now);
        progress.setRev(0);
        data.mapper(LessonProgressMapper.class).insert(progress);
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

    private void insertSubmission(String assignmentId, String enrollmentId, String userId, int version,
                                  String status, Integer score, LocalDateTime submittedAt, LocalDateTime deletedAt) {
        Submission submission = new Submission();
        submission.setId(UUID.randomUUID().toString());
        submission.setAssignmentId(assignmentId);
        submission.setEnrollmentId(enrollmentId);
        submission.setUserId(userId);
        submission.setVersion(version);
        submission.setStatus(status);
        submission.setScore(score);
        submission.setSubmittedAt(submittedAt);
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

    private void insertAttempt(String examId, String userId, int attemptNo, String status, Integer score,
                               LocalDateTime submittedAt) {
        Attempt attempt = new Attempt();
        attempt.setId(UUID.randomUUID().toString());
        attempt.setExamId(examId);
        attempt.setUserId(userId);
        attempt.setAttemptNo(attemptNo);
        attempt.setStatus(status);
        attempt.setStartedAt(submittedAt.minusMinutes(30));
        attempt.setSubmittedAt(submittedAt);
        attempt.setScore(score);
        attempt.setUpdatedAt(LocalDateTime.now());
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

    private static Map<String, Object> itemByAssignment(List<Map<String, Object>> items, String assignmentId) {
        return items.stream().filter(item -> assignmentId.equals(item.get("assignmentId")))
                .findFirst().orElseThrow();
    }
}

/**
 * LRN-10 学习督导聚合端点（分册2 §2/§4；L2 实施批 2026-12-16）：
 * GET /api/learn/supervision?childUserId=&from=&to= —— 四口径同源双读差=0 只读聚合。
 *
 * <p>四口径数据源（单一事实；不新建独立数据路径，分册2 §1）：
 * ① 时长=parental_usage_daily domain=learn 行（SPI ParentalGovernance.listDomainUsage 薄委托，
 *    与 GET /api/parental/usage 同表同查询；SPI 内过滤 domain=learn）；
 * ② 课时=learn_lesson_progress completed（LmsSupport.completedLessonCount 共享 helper——与
 *    GET /api/learn/courses 的 completedLessons 同函数调用=构造性差 0）；
 * ③ 作业=learn_submission 最新版（SubmissionMapper.listByUserId 新增；与子端提交端点同表，
 *    uk(assignment,user,version) 取最大 version；四态 draft/submitted/graded/returned）；
 * ④ 考试=learn_attempt（AttemptMapper.listByUserId 新增；与子端尝试端点同表，uk(exam,user,attempt_no)；
 *    bestScore=graded 尝试分最大值——成绩簿聚合口径 LMS §7.2#2 未决不裁，仅取 bestScore 不聚合争议口径）。</p>
 *
 * <p>G16 范围=授权即 scope 判定（分册2 §2；不新增权限点——parental:* 种子仅 admin 会排除守护人，
 * 与批准提案①冲突）：admin=任意儿童；守护人=family_child active 在管（SPI managesChild）；
 * 其余=404 不泄露（消息同形；儿童自查=404，儿童非自身守护人）。childUserId 缺失=422；
 * from/to=ISO 日期缺省近 7 天含当日、from>to=422、非法日期 422（GET /api/parental/usage 先例同口径）。
 * 注记：GET /api/parental/usage 的 usage:read 种子仅 admin→守护人 403（COM-12 未决#7）——本端点
 * 不继承该缺口（SPI managesChild scope 判定，守护人可查在管儿童督导）。</p>
 *
 * <p>口径标注：在管课程集=儿童 alive 报名 status∈{active,completed}（dropped 排除——口径登记索引 §6#6，
 * 任务书标注项）；课程自身状态不过滤（draft/published/archived 均呈现，报名关系即授权依据）；
 * 课程软删行排除（deleted_at≠null 的课程挂不上任何面板）。逾期标红=SC-L06 步6（dueAt<now ∧ 无非 draft
 * 提交；只读标记不改数据）。隐私口径=批准提案①：仅域级秒数，响应不含 per-item 明细/PIN/策略明文。</p>
 *
 * <p>SPI 缺失防御：learn 硬依赖 parental（LearnPlugin 启动直取，缺失=宿主启动失败），生产分支不可达；
 * 测试期三参 Ctx（parental=null）→ INTERNAL 拒绝（fail-closed：scope 无法判定则不放行督导数据；
 * 设计分册2 §4 标注 503——ErrorCode 枚举无 503 映射且 server-api 不在本批写范围，以 500 承载并披露偏差）。</p>
 *
 * <p>纪律：信封 json() 只写 data（fe-fm 教训）；camelCase；时间 RFC3339（G12）；只读 GET 唯一
 * （家长不能代改孩子进度，卷3:87 验收）；单次聚合不分页（数据量=单儿童在管课程规模）；
 * 路由顺序：先于 LearnEndpoints 注册（回归=LearnRouteOrderTest）。</p>
 */
package com.bb_docs.hermitix.learn;

import com.bb_docs.hermitix.learn.mapper.AssignmentMapper;
import com.bb_docs.hermitix.learn.mapper.AttemptMapper;
import com.bb_docs.hermitix.learn.mapper.CourseMapper;
import com.bb_docs.hermitix.learn.mapper.EnrollmentMapper;
import com.bb_docs.hermitix.learn.mapper.ExamMapper;
import com.bb_docs.hermitix.learn.mapper.LessonMapper;
import com.bb_docs.hermitix.learn.mapper.SubmissionMapper;
import com.bb_docs.hermitix.learn.model.Assignment;
import com.bb_docs.hermitix.learn.model.Attempt;
import com.bb_docs.hermitix.learn.model.Course;
import com.bb_docs.hermitix.learn.model.Enrollment;
import com.bb_docs.hermitix.learn.model.Exam;
import com.bb_docs.hermitix.learn.model.Lesson;
import com.bb_docs.hermitix.learn.model.Submission;
import com.bb_docs.hermitix.learn.service.LearnGuard;
import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import com.bb_docs.hermitix.server.api.http.HttpExchange;
import com.bb_docs.hermitix.server.api.http.Middleware;
import com.bb_docs.hermitix.server.api.http.Router;
import com.bb_docs.hermitix.server.api.security.Principal;
import com.bb_docs.hermitix.server.api.spi.AuthService;
import com.bb_docs.hermitix.server.api.spi.DomainUsageDaily;
import com.bb_docs.hermitix.server.api.spi.ParentalGovernance;

import java.time.LocalDate;
import java.time.LocalDateTime;
import java.time.format.DateTimeParseException;
import java.util.ArrayList;
import java.util.Comparator;
import java.util.LinkedHashMap;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;

/** LRN-10 学习督导聚合端点（类注见文件头；本类=GET /api/learn/supervision 唯一只读路由）。 */
final class LmsSupervisionEndpoints {

    /** 作业四态之外：无任何提交行的占位状态（计数 notSubmitted 口径）。 */
    private static final String STATUS_NOT_SUBMITTED = "not_submitted";

    private LmsSupervisionEndpoints() {
    }

    static void register(Router router, LearnEndpoints.Ctx c) {
        Middleware guard = LearnGuard.guard(c.auth());
        router.get("/api/learn/supervision", guard, e -> supervision(e, c));
    }

    // ---------- 主流程 ----------

    private static void supervision(HttpExchange e, LearnEndpoints.Ctx c) {
        Map<String, String> q = e.request().queryParams();
        String childUserId = q.get("childUserId");
        if (childUserId == null || childUserId.isBlank()) {
            throw new ApiException(ErrorCode.VALIDATION, "缺少 childUserId");
        }
        childUserId = childUserId.trim();
        ParentalGovernance governance = requireGovernance(c);
        Principal principal = principalOf(e, c.auth());
        // G16 范围=授权即 scope 判定（不新增权限点）：admin 任意 / 守护人在管 / 其余 404 同形不泄露
        if (!principal.hasRole("admin") && !governance.managesChild(principal.userId(), childUserId)) {
            throw new ApiException(ErrorCode.NOT_FOUND, "儿童不存在: " + childUserId);
        }
        LocalDate today = LocalDate.now();
        LocalDate from = requireQueryDate(e, "from", today.minusDays(6));
        LocalDate to = requireQueryDate(e, "to", today);
        if (from.isAfter(to)) {
            throw new ApiException(ErrorCode.VALIDATION, "from 不得晚于 to");
        }

        // 在管课程集=儿童 alive 报名 status∈{active,completed}（dropped 排除，口径登记索引 §6#6）
        List<Enrollment> enrollments = c.data().mapper(EnrollmentMapper.class).listByUserId(childUserId).stream()
                .filter(LmsSupport::alive)
                .filter(enrollment -> "active".equals(enrollment.getStatus()) || "completed".equals(enrollment.getStatus()))
                .toList();
        // 作业/考试按用户一次取全，端点内分组（uk 语义：submission 按 assignment 取最大 version；attempt 全量）
        List<Submission> allSubmissions = c.data().mapper(SubmissionMapper.class).listByUserId(childUserId);
        Map<String, Submission> latestSubmissions = latestSubmissionsByAssignment(allSubmissions);
        Set<String> nonDraftAssignments = assignmentsWithNonDraftSubmission(allSubmissions);
        Map<String, List<Attempt>> attemptsByExam = attemptsByExam(
                c.data().mapper(AttemptMapper.class).listByUserId(childUserId));

        Map<String, Object> out = new LinkedHashMap<>();
        out.put("childUserId", childUserId);
        out.put("from", from.toString());
        out.put("to", to.toString());
        out.put("usage", usagePanel(governance, childUserId, from, to));
        out.put("lessons", lessonsPanel(c, enrollments));
        out.put("assignments", assignmentsPanel(c, enrollments, latestSubmissions, nonDraftAssignments));
        out.put("exams", examsPanel(c, enrollments, attemptsByExam));
        e.response().json(200, out);
    }

    // ---------- 口径①：时长（SPI 薄委托；与 GET /api/parental/usage 同表同查询） ----------

    private static Map<String, Object> usagePanel(ParentalGovernance governance, String childUserId,
                                                  LocalDate from, LocalDate to) {
        List<DomainUsageDaily> rows = governance.listDomainUsage(childUserId,
                LmsSupport.PARENTAL_DOMAIN_LEARN, from, to);
        long totalSeconds = 0;
        List<Map<String, Object>> days = new ArrayList<>();
        for (DomainUsageDaily row : rows) {
            if (row == null) {
                continue;
            }
            Map<String, Object> item = new LinkedHashMap<>();
            item.put("date", row.date() == null ? null : row.date().toString());
            item.put("seconds", row.seconds());
            days.add(item);
            totalSeconds += row.seconds();
        }
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("totalSeconds", totalSeconds);
        out.put("days", days);
        return out;
    }

    // ---------- 口径②：课时（共享 helper；与课程列表 completedLessons 构造性差 0） ----------

    private static Map<String, Object> lessonsPanel(LearnEndpoints.Ctx c, List<Enrollment> enrollments) {
        List<Map<String, Object>> items = new ArrayList<>();
        int totalCompleted = 0;
        for (Enrollment enrollment : enrollments) {
            Course course = aliveCourse(c, enrollment.getCourseId());
            if (course == null) {
                continue;
            }
            List<Lesson> lessons = aliveLessons(c.data().mapper(LessonMapper.class).listByCourseId(course.getId()));
            int total = lessons.size();
            int completed = LmsSupport.completedLessonCount(c, course.getId(), enrollment.getUserId(), lessons);
            Map<String, Object> item = new LinkedHashMap<>();
            item.put("courseId", course.getId());
            item.put("title", course.getTitle());
            item.put("totalLessons", total);
            item.put("completedLessons", completed);
            // progressPercent 公式与 LmsCourseEndpoints.listCourses 同式（round(completed*100/total)）
            item.put("progressPercent", total == 0 ? 0 : (int) Math.round(completed * 100.0 / total));
            items.add(item);
            totalCompleted += completed;
        }
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("items", items);
        out.put("totalCompleted", totalCompleted);
        return out;
    }

    // ---------- 口径③：作业（最新版提交；逾期标红 SC-L06 步6） ----------

    private static Map<String, Object> assignmentsPanel(LearnEndpoints.Ctx c, List<Enrollment> enrollments,
                                                        Map<String, Submission> latestSubmissions,
                                                        Set<String> nonDraftAssignments) {
        LocalDateTime now = LocalDateTime.now();
        List<Map<String, Object>> items = new ArrayList<>();
        int submitted = 0;
        int graded = 0;
        int overdue = 0;
        for (Enrollment enrollment : enrollments) {
            Course course = aliveCourse(c, enrollment.getCourseId());
            if (course == null) {
                continue;
            }
            for (Assignment assignment : aliveAssignments(c.data().mapper(AssignmentMapper.class).listByCourseId(course.getId()))) {
                Submission submission = latestSubmissions.get(assignment.getId());
                String status = submission == null ? STATUS_NOT_SUBMITTED : submission.getStatus();
                // 逾期=dueAt<now ∧ 无非 draft 提交（SC-L06 步6；历史版本 graded/returned 亦计=已交过）
                boolean isOverdue = assignment.getDueAt() != null && now.isAfter(assignment.getDueAt())
                        && !nonDraftAssignments.contains(assignment.getId());
                Map<String, Object> item = new LinkedHashMap<>();
                item.put("assignmentId", assignment.getId());
                item.put("courseId", course.getId());
                item.put("title", assignment.getTitle());
                item.put("dueAt", LmsSupport.rfc3339(assignment.getDueAt()));
                item.put("status", status);
                item.put("score", submission == null ? null : submission.getScore());
                item.put("maxScore", assignment.getMaxScore());
                item.put("submittedAt", submission == null ? null : LmsSupport.rfc3339(submission.getSubmittedAt()));
                item.put("overdue", isOverdue);
                items.add(item);
                if ("submitted".equals(status) || "graded".equals(status) || "returned".equals(status)) {
                    submitted++;
                }
                if ("graded".equals(status) || "returned".equals(status)) {
                    graded++;
                }
                if (isOverdue) {
                    overdue++;
                }
            }
        }
        Map<String, Object> counts = new LinkedHashMap<>();
        counts.put("submitted", submitted);
        counts.put("graded", graded);
        counts.put("notSubmitted", items.size() - submitted);
        counts.put("overdue", overdue);
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("items", items);
        out.put("counts", counts);
        return out;
    }

    // ---------- 口径④：考试（bestScore=graded 尝试分最大值；成绩簿聚合口径未决不裁） ----------

    private static Map<String, Object> examsPanel(LearnEndpoints.Ctx c, List<Enrollment> enrollments,
                                                  Map<String, List<Attempt>> attemptsByExam) {
        List<Map<String, Object>> items = new ArrayList<>();
        for (Enrollment enrollment : enrollments) {
            Course course = aliveCourse(c, enrollment.getCourseId());
            if (course == null) {
                continue;
            }
            for (Exam exam : aliveExams(c.data().mapper(ExamMapper.class).listByCourseId(course.getId()))) {
                List<Attempt> attempts = attemptsByExam.getOrDefault(exam.getId(), List.of());
                List<Map<String, Object>> attemptItems = new ArrayList<>();
                Integer bestScore = null;
                for (Attempt attempt : attempts) {
                    Map<String, Object> item = new LinkedHashMap<>();
                    item.put("attemptNo", attempt.getAttemptNo());
                    item.put("status", attempt.getStatus());
                    item.put("score", attempt.getScore());
                    item.put("submittedAt", LmsSupport.rfc3339(attempt.getSubmittedAt()));
                    attemptItems.add(item);
                    if ("graded".equals(attempt.getStatus()) && attempt.getScore() != null
                            && (bestScore == null || attempt.getScore() > bestScore)) {
                        bestScore = attempt.getScore();
                    }
                }
                Map<String, Object> examItem = new LinkedHashMap<>();
                examItem.put("examId", exam.getId());
                examItem.put("courseId", course.getId());
                examItem.put("title", exam.getTitle());
                examItem.put("bestScore", bestScore);
                examItem.put("attempts", attemptItems);
                items.add(examItem);
            }
        }
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("items", items);
        return out;
    }

    // ---------- 分组/范围/校验工具 ----------

    /** 提交按 assignment 分组取最大 version（仅 alive 行；version null 视 0）。 */
    private static Map<String, Submission> latestSubmissionsByAssignment(List<Submission> rows) {
        Map<String, Submission> out = new LinkedHashMap<>();
        for (Submission row : rows) {
            if (row == null || row.getDeletedAt() != null || row.getAssignmentId() == null) {
                continue;
            }
            Submission current = out.get(row.getAssignmentId());
            if (current == null || versionOf(row) > versionOf(current)) {
                out.put(row.getAssignmentId(), row);
            }
        }
        return out;
    }

    private static int versionOf(Submission submission) {
        return submission.getVersion() == null ? 0 : submission.getVersion();
    }

    /** 存在非 draft 提交的 assignmentId 集（逾期判定数据面；仅 alive 行；单次用户级查询端点内分组）。 */
    private static Set<String> assignmentsWithNonDraftSubmission(List<Submission> rows) {
        Set<String> out = new LinkedHashSet<>();
        for (Submission row : rows) {
            if (row == null || row.getDeletedAt() != null || row.getAssignmentId() == null) {
                continue;
            }
            if (row.getStatus() != null && !"draft".equals(row.getStatus())) {
                out.add(row.getAssignmentId());
            }
        }
        return out;
    }

    /** 尝试按 exam 分组（仅 alive 行；组内按 attemptNo 升序）。 */
    private static Map<String, List<Attempt>> attemptsByExam(List<Attempt> rows) {
        Map<String, List<Attempt>> out = new LinkedHashMap<>();
        for (Attempt row : rows) {
            if (row == null || row.getDeletedAt() != null || row.getExamId() == null) {
                continue;
            }
            out.computeIfAbsent(row.getExamId(), key -> new ArrayList<>()).add(row);
        }
        out.values().forEach(list -> list.sort(Comparator.comparingInt(
                attempt -> attempt.getAttemptNo() == null ? 0 : attempt.getAttemptNo())));
        return out;
    }

    /** 课程存在且未软删（软删课程挂不上任何面板——报名行保留待恢复口径）。 */
    private static Course aliveCourse(LearnEndpoints.Ctx c, String courseId) {
        Course course = c.data().mapper(CourseMapper.class).findById(courseId);
        return course != null && course.getDeletedAt() == null ? course : null;
    }

    private static List<Assignment> aliveAssignments(List<Assignment> rows) {
        return rows.stream().filter(row -> row != null && row.getDeletedAt() == null).toList();
    }

    private static List<Exam> aliveExams(List<Exam> rows) {
        return rows.stream().filter(row -> row != null && row.getDeletedAt() == null).toList();
    }

    private static List<Lesson> aliveLessons(List<Lesson> rows) {
        return rows.stream().filter(row -> row != null && row.getDeletedAt() == null).toList();
    }

    /** SPI 缺失防御（硬依赖下生产不可达；fail-closed——scope 无法判定则不放行督导数据）。 */
    private static ParentalGovernance requireGovernance(LearnEndpoints.Ctx c) {
        ParentalGovernance governance = c.parental();
        if (governance == null) {
            throw new ApiException(ErrorCode.INTERNAL, "家长治理服务不可用");
        }
        return governance;
    }

    /** 当前主体（attr 优先=测试预置；回落 guard ScopedValue 绑定；无则 401——ParentalEndpoints.principalOf 同口径）。 */
    private static Principal principalOf(HttpExchange e, AuthService auth) {
        Principal principal = e.attr(LearnGuard.PRINCIPAL_ATTR, Principal.class);
        if (principal == null && auth != null) {
            principal = auth.current();
        }
        if (principal == null) {
            throw ApiException.unauthorized("当前请求未认证");
        }
        return principal;
    }

    /** 查询日期参数：ISO（yyyy-MM-dd）；缺省=默认值；非法格式 422（GET /api/parental/usage 先例同口径）。 */
    private static LocalDate requireQueryDate(HttpExchange e, String name, LocalDate def) {
        String raw = e.request().queryParams().get(name);
        if (raw == null || raw.isBlank()) {
            return def;
        }
        try {
            return LocalDate.parse(raw.trim());
        } catch (DateTimeParseException failure) {
            throw new ApiException(ErrorCode.VALIDATION, name + " 须为 ISO 日期（yyyy-MM-dd）");
        }
    }
}

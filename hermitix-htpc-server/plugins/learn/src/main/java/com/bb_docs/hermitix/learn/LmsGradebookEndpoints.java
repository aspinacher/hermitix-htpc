/**
 * LRN-09 成绩簿聚合端点（卷3 LRN-09「成绩簿（记录/趋势/口径）」；实施批 2026-12-16）：
 * GET /api/learn/gradebook?childUserId=&courseId=&from=&to= —— 默认「最高」口径+留痕的成绩簿聚合，只读。
 *
 * <p>聚合口径（默认最高+留痕；LMS §7.2#2 未决——按卷3 默认最高落地，产品复核标注，不擅裁争议口径）：
 * ① 作业分=learn_submission 最新版（uk(assignment,user,version) 取最大 version；分组函数与督导端点
 *    LmsSupervisionEndpoints.latestSubmissionsByAssignment 同函数调用=构造性同源双读差 0；
 *    status 四态+not_submitted 占位）；
 * ② 考试分=learn_attempt bestScore=graded 尝试分最大值（LmsSupport.bestGradedScore 与督导端点
 *    同函数调用=构造性差 0）；
 * ③ 响应恒带 scoringCriteria="highest" 留痕（产品可配其他口径时扩展；UI 呈现口径留痕）；
 * ④ 综合=按课程分组呈现作业+考试两类成绩；跨课程合计在 totals（不做加权综合分——口径未决不擅裁）。</p>
 *
 * <p>趋势（按时间排序）：每个已评分事件一个序列点（作业=最新版 graded/returned 且 gradedAt/score 非空，
 * 时间=gradedAt；考试=每个 graded 且 score 非空的尝试，时间=评分写入 updatedAt），按时间轴升序（at→kind→itemId
 * 稳定排序）；from/to 窗口过滤（日期含端点；缺省近 7 天含当日——督导端点先例）。作业/考试聚合为现状
 * （最新版/bestScore）不设窗口——与督导端点同口径（from/to 仅约束时序）。</p>
 *
 * <p>G16 范围=授权即 scope 判定（与 LRN-10 同判定）：admin=任意儿童；守护人=family_child active 在管
 * （SPI managesChild）；其余=404 同形不泄露（消息同形；儿童自查=404，儿童非自身守护人）。childUserId
 * 缺失=422；courseId 越在管集（未报名/dropped/课程软删）=404 同形；from/to=ISO 日期缺省近 7 天含当日、
 * from>to=422、非法日期 422（GET /api/parental/usage 先例同口径）。</p>
 *
 * <p>同源纪律：与 LRN-10 督导端点同表同查询同分组函数（SubmissionMapper.listByUserId +
 * AttemptMapper.listByUserId + latestSubmissionsByAssignment/attemptsByExam/bestGradedScore 共享 helper），
 * 不新建独立数据路径——同源双读差=0 构造性保证（测试断言值相等）。</p>
 *
 * <p>纪律：信封 json() 只写 data（fe-fm 教训）；camelCase；时间 RFC3339（G12）；只读 GET 唯一
 * （卷3:87——家长不能代改孩子成绩）；单次聚合不分页（数据量=单儿童在管课程规模）；路由顺序：先于
 * LearnEndpoints 注册（回归=LearnRouteOrderTest）；SPI 缺失 fail-closed（同督导，500 承载披露偏差）。</p>
 */
package com.bb_docs.hermitix.learn;

import com.bb_docs.hermitix.learn.mapper.AssignmentMapper;
import com.bb_docs.hermitix.learn.mapper.AttemptMapper;
import com.bb_docs.hermitix.learn.mapper.EnrollmentMapper;
import com.bb_docs.hermitix.learn.mapper.ExamMapper;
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
import com.bb_docs.hermitix.server.api.http.Middleware;
import com.bb_docs.hermitix.server.api.http.Router;
import com.bb_docs.hermitix.server.api.security.Principal;
import com.bb_docs.hermitix.server.api.spi.ParentalGovernance;

import java.time.LocalDate;
import java.time.LocalDateTime;
import java.util.ArrayList;
import java.util.Comparator;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/** LRN-09 成绩簿聚合端点（类注见文件头；本类=GET /api/learn/gradebook 唯一只读路由）。 */
final class LmsGradebookEndpoints {

    /** 计分口径留痕常量：默认「最高」（卷3 LRN-09 原文；LMS §7.2#2 未决——产品复核标注，不擅裁争议口径；
     * 产品可配其他口径时扩展，响应恒带 scoringCriteria 留痕）。 */
    static final String SCORING_CRITERIA_HIGHEST = "highest";

    private LmsGradebookEndpoints() {
    }

    static void register(Router router, LearnEndpoints.Ctx c) {
        Middleware guard = LearnGuard.guard(c.auth());
        router.get("/api/learn/gradebook", guard, e -> gradebook(e, c));
    }

    // ---------- 主流程 ----------

    private static void gradebook(HttpExchange e, LearnEndpoints.Ctx c) {
        Map<String, String> q = e.request().queryParams();
        String childUserId = q.get("childUserId");
        if (childUserId == null || childUserId.isBlank()) {
            throw new ApiException(ErrorCode.VALIDATION, "缺少 childUserId");
        }
        childUserId = childUserId.trim();
        ParentalGovernance governance = LmsSupport.requireGovernance(c);
        Principal principal = LmsSupport.principalOf(e, c.auth());
        // G16 范围=授权即 scope 判定（与 LRN-10 同判定）：admin 任意 / 守护人在管 / 其余 404 同形不泄露
        if (!principal.hasRole("admin") && !governance.managesChild(principal.userId(), childUserId)) {
            throw new ApiException(ErrorCode.NOT_FOUND, "儿童不存在: " + childUserId);
        }
        LocalDate today = LocalDate.now();
        LocalDate from = LmsSupport.requireQueryDate(e, "from", today.minusDays(6));
        LocalDate to = LmsSupport.requireQueryDate(e, "to", today);
        if (from.isAfter(to)) {
            throw new ApiException(ErrorCode.VALIDATION, "from 不得晚于 to");
        }
        String courseIdRaw = q.get("courseId");
        final String courseId = courseIdRaw == null || courseIdRaw.isBlank() ? null : courseIdRaw.trim();

        // 在管课程集=儿童 alive 报名 status∈{active,completed}（dropped 排除；与督导端点同口径）
        List<Enrollment> enrollments = c.data().mapper(EnrollmentMapper.class).listByUserId(childUserId).stream()
                .filter(LmsSupport::alive)
                .filter(enrollment -> "active".equals(enrollment.getStatus()) || "completed".equals(enrollment.getStatus()))
                .toList();
        // courseId 过滤：越在管集（未报名/dropped/课程软删）→ 404 同形不泄露（G16）
        if (courseId != null) {
            boolean inScope = enrollments.stream()
                    .anyMatch(enrollment -> courseId.equals(enrollment.getCourseId())
                            && LmsSupervisionEndpoints.aliveCourse(c, enrollment.getCourseId()) != null);
            if (!inScope) {
                throw new ApiException(ErrorCode.NOT_FOUND, "课程不存在: " + courseId);
            }
        }
        // 同表同源同分组函数（构造性双读差 0；与 LRN-10 督导端点一致，不新建独立数据路径）
        List<Submission> allSubmissions = c.data().mapper(SubmissionMapper.class).listByUserId(childUserId);
        Map<String, Submission> latestSubmissions = LmsSupervisionEndpoints.latestSubmissionsByAssignment(allSubmissions);
        Map<String, List<Attempt>> attemptsByExam = LmsSupervisionEndpoints.attemptsByExam(
                c.data().mapper(AttemptMapper.class).listByUserId(childUserId));

        List<Map<String, Object>> courses = new ArrayList<>();
        int assignmentTotal = 0;
        int gradedAssignmentCount = 0;
        long assignmentScoreSum = 0;
        int assignmentScoreN = 0;
        int examTotal = 0;
        int gradedExamCount = 0;
        long examScoreSum = 0;
        int examScoreN = 0;

        for (Enrollment enrollment : enrollments) {
            if (courseId != null && !courseId.equals(enrollment.getCourseId())) {
                continue;
            }
            Course course = LmsSupervisionEndpoints.aliveCourse(c, enrollment.getCourseId());
            if (course == null) {
                continue;
            }
            // 作业聚合：最新版提交（与督导端点作业面板同形状+gradedAt 留痕）
            List<Map<String, Object>> assignmentItems = new ArrayList<>();
            List<TrendPoint> trendPoints = new ArrayList<>();
            for (Assignment assignment : LmsSupervisionEndpoints.aliveAssignments(
                    c.data().mapper(AssignmentMapper.class).listByCourseId(course.getId()))) {
                Submission submission = latestSubmissions.get(assignment.getId());
                String status = submission == null ? LmsSupervisionEndpoints.STATUS_NOT_SUBMITTED : submission.getStatus();
                Map<String, Object> item = new LinkedHashMap<>();
                item.put("assignmentId", assignment.getId());
                item.put("title", assignment.getTitle());
                item.put("status", status);
                item.put("score", submission == null ? null : submission.getScore());
                item.put("maxScore", assignment.getMaxScore());
                item.put("submittedAt", submission == null ? null : LmsSupport.rfc3339(submission.getSubmittedAt()));
                item.put("gradedAt", submission == null ? null : LmsSupport.rfc3339(submission.getGradedAt()));
                assignmentItems.add(item);
                assignmentTotal++;
                boolean gradedLike = submission != null
                        && ("graded".equals(status) || "returned".equals(status));
                if (gradedLike) {
                    gradedAssignmentCount++;
                    if (submission.getScore() != null) {
                        assignmentScoreSum += submission.getScore();
                        assignmentScoreN++;
                    }
                    // 趋势点：作业评分事件（gradedAt 非空且 score 非空；窗口过滤在 addTrendPoint）
                    addTrendPoint(trendPoints, submission.getGradedAt(), "assignment", assignment.getId(),
                            assignment.getTitle(), submission.getScore(), null, from, to);
                }
            }
            // 考试聚合：bestScore=graded 最高（共享 helper）+ attemptsCount + gradedAt 留痕
            List<Map<String, Object>> examItems = new ArrayList<>();
            for (Exam exam : LmsSupervisionEndpoints.aliveExams(
                    c.data().mapper(ExamMapper.class).listByCourseId(course.getId()))) {
                List<Attempt> attempts = attemptsByExam.getOrDefault(exam.getId(), List.of());
                Integer bestScore = LmsSupport.bestGradedScore(attempts);
                Map<String, Object> item = new LinkedHashMap<>();
                item.put("examId", exam.getId());
                item.put("title", exam.getTitle());
                item.put("bestScore", bestScore);
                item.put("maxScore", exam.getMaxScore());
                item.put("attemptsCount", attempts.size());
                item.put("gradedAt", LmsSupport.rfc3339(LmsSupport.bestGradedAt(attempts, bestScore)));
                examItems.add(item);
                examTotal++;
                if (bestScore != null) {
                    gradedExamCount++;
                    examScoreSum += bestScore;
                    examScoreN++;
                }
                // 趋势点：每个 graded 尝试一个序列点（时间=评分写入 updatedAt；窗口过滤在 addTrendPoint）
                for (Attempt attempt : attempts) {
                    if ("graded".equals(attempt.getStatus()) && attempt.getScore() != null) {
                        addTrendPoint(trendPoints, attempt.getUpdatedAt(), "exam", exam.getId(),
                                exam.getTitle(), attempt.getScore(), attempt.getAttemptNo(), from, to);
                    }
                }
            }
            // 趋势按时间轴升序（at→kind→itemId 稳定排序；卷3 LRN-09「趋势图按时间轴正确排序」）
            trendPoints.sort(Comparator.comparing(TrendPoint::at)
                    .thenComparing(TrendPoint::kind).thenComparing(TrendPoint::itemId));
            Map<String, Object> courseItem = new LinkedHashMap<>();
            courseItem.put("courseId", course.getId());
            courseItem.put("title", course.getTitle());
            courseItem.put("assignments", assignmentItems);
            courseItem.put("exams", examItems);
            courseItem.put("trend", trendItems(trendPoints));
            courses.add(courseItem);
        }

        Map<String, Object> totals = new LinkedHashMap<>();
        totals.put("assignments", assignmentTotal);
        totals.put("gradedAssignments", gradedAssignmentCount);
        totals.put("exams", examTotal);
        totals.put("gradedExams", gradedExamCount);
        totals.put("avgAssignmentScore", average(assignmentScoreSum, assignmentScoreN));
        totals.put("avgExamBestScore", average(examScoreSum, examScoreN));

        Map<String, Object> out = new LinkedHashMap<>();
        out.put("childUserId", childUserId);
        out.put("courseId", courseId);
        out.put("from", from.toString());
        out.put("to", to.toString());
        out.put("scoringCriteria", SCORING_CRITERIA_HIGHEST);
        out.put("courses", courses);
        out.put("totals", totals);
        e.response().json(200, out);
    }

    // ---------- 趋势/统计工具 ----------

    /** 趋势序列点载体（已评分事件；LocalDateTime 排序后序列化，避免 RFC3339 字符串排序歧义）。 */
    private record TrendPoint(LocalDateTime at, String kind, String itemId, String title,
                             Integer score, Integer attemptNo) {
    }

    /** 趋势点入列（score/at 缺失跳过；from/to 日期含端点窗口过滤——缺省近 7 天先例，仅约束时序）。 */
    private static void addTrendPoint(List<TrendPoint> sink, LocalDateTime at, String kind, String itemId,
                                      String title, Integer score, Integer attemptNo, LocalDate from, LocalDate to) {
        if (at == null || score == null) {
            return;
        }
        LocalDate date = at.toLocalDate();
        if (date.isBefore(from) || date.isAfter(to)) {
            return;
        }
        sink.add(new TrendPoint(at, kind, itemId, title, score, attemptNo));
    }

    /** 趋势点序列化（date+at+kind+itemId+title+score[+attemptNo]；camelCase；RFC3339 G12）。 */
    private static List<Map<String, Object>> trendItems(List<TrendPoint> points) {
        List<Map<String, Object>> out = new ArrayList<>();
        for (TrendPoint point : points) {
            Map<String, Object> item = new LinkedHashMap<>();
            item.put("date", point.at().toLocalDate().toString());
            item.put("at", LmsSupport.rfc3339(point.at()));
            item.put("kind", point.kind());
            item.put("itemId", point.itemId());
            item.put("title", point.title());
            item.put("score", point.score());
            if (point.attemptNo() != null) {
                item.put("attemptNo", point.attemptNo());
            }
            out.add(item);
        }
        return out;
    }

    /** 均值（一位小数；无行 → null）。描述统计=已呈现得分的均值，非争议口径再聚合（总分口径未决不擅裁）。 */
    private static Double average(long sum, int count) {
        return count == 0 ? null : Math.round(sum * 10.0 / count) / 10.0;
    }
}

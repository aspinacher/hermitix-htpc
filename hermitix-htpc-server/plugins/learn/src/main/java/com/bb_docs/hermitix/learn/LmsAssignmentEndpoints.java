package com.bb_docs.hermitix.learn;

import com.bb_docs.hermitix.learn.mapper.AssignmentMapper;
import com.bb_docs.hermitix.learn.mapper.CourseMapper;
import com.bb_docs.hermitix.learn.mapper.CourseMemberMapper;
import com.bb_docs.hermitix.learn.mapper.LessonMapper;
import com.bb_docs.hermitix.learn.mapper.SubmissionMapper;
import com.bb_docs.hermitix.learn.model.Assignment;
import com.bb_docs.hermitix.learn.model.Course;
import com.bb_docs.hermitix.learn.model.CourseMember;
import com.bb_docs.hermitix.learn.model.Enrollment;
import com.bb_docs.hermitix.learn.model.Lesson;
import com.bb_docs.hermitix.learn.model.Submission;
import com.bb_docs.hermitix.learn.service.LearnGuard;
import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import com.bb_docs.hermitix.server.api.http.HttpExchange;
import com.bb_docs.hermitix.server.api.http.Middleware;
import com.bb_docs.hermitix.server.api.http.Router;
import com.fasterxml.jackson.databind.JsonNode;

import java.time.LocalDateTime;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.UUID;

/** G6 LMS · B3 作业组端点（分册1 §3.2 作业组 4 路径族/卷4 L5.1 路由全集）：
 * 作业 CRUD + 提交（uk 含 version 幂等）+ 成绩录入（批改）。
 *
 * <p>纪律（B3 任务书）：信封 json() 只写 data；G16——非属主/不存在一律 404 不泄露；
 * PUT rev 乐观锁（作业=结构实体 requireRev：缺失 400/不一致 409；批改=工作流写入 optionalRev 从宽，
 * 对齐 B2 报名/进度惯例）；分页 limit/offset；camelCase 请求响应；时间 RFC3339 带时区（G12）。
 * 软删（deleted_at）策略在端点层（B1 mapper 为通用 CRUD）。</p>
 *
 * <p>提交四态机（LRN-07 四态不跳态；learn_submission.status=draft/submitted/graded/returned）：
 * 新建按载荷派生 draft（空载荷）或 submitted（载荷齐备）；批改路由只产生 graded/returned；
 * draft 不可批改（跳过 submitted 即跳态）、returned 只读（重做=新版本 POST，uk version 保留历史）。
 * 逾期纪律：due_at 已过且 allow_late=0 → 409 不收新提交；allow_late=1 → 收（submitted_at 留痕）。</p>
 *
 * <p>权限（分册1 §3.3）：作业创建/修改/删除/批改=owner 或 active teacher 成员（requireAuthorizableCourse）；
 * 提交=报名有效（active/completed，dropped 404）；列表可见性=owner ∪ 成员课程（同 B2 listCourses 口径）。</p>
 *
 * <p>路由顺序纪律：新路径全部位于 /api/learn/{assignments,submissions}/**，与既有路由族零交叠
 * （first-match-wins 无碰撞；回归=LearnRouteOrderTest）。</p> */
final class LmsAssignmentEndpoints {

    private LmsAssignmentEndpoints() {
    }

    static void register(Router router, LearnEndpoints.Ctx c) {
        Middleware guard = LearnGuard.guard(c.auth());
        // 作业 CRUD（结构实体：PUT rev 必填）
        router.get("/api/learn/assignments", guard, e -> listAssignments(e, c));
        router.post("/api/learn/assignments", guard, e -> createAssignment(e, c));
        router.put("/api/learn/assignments/{id}", guard, e -> updateAssignment(e, c));
        router.delete("/api/learn/assignments/{id}", guard, e -> deleteAssignment(e, c));
        // 提交（uk(assignment_id,user_id,version) 幂等）与批改（teacher）
        router.get("/api/learn/assignments/{id}/submissions", guard, e -> listSubmissions(e, c));
        router.post("/api/learn/assignments/{id}/submissions", guard, e -> createSubmission(e, c));
        router.put("/api/learn/submissions/{id}", guard, e -> gradeSubmission(e, c));
    }

    // ---------- 作业列表/创建 ----------

    /** 列表：courseId 给定=该课程（可见性校验）；缺省=owner ∪ 成员课程全集（B2 listCourses 同口径）。 */
    private static void listAssignments(HttpExchange e, LearnEndpoints.Ctx c) {
        String userId = LearnGuard.userIdOf(e, c.auth());
        LmsSupport.Page page = LmsSupport.parsePage(e);
        String courseId = e.request().queryParams().get("courseId");
        List<Assignment> rows;
        if (courseId != null && !courseId.isBlank()) {
            LmsSupport.requireVisibleCourse(c, userId, courseId.trim());
            rows = aliveAssignments(c.data().mapper(AssignmentMapper.class).listByCourseId(courseId.trim()));
        } else {
            rows = new ArrayList<>();
            for (Course course : visibleCourses(c, userId)) {
                rows.addAll(aliveAssignments(c.data().mapper(AssignmentMapper.class).listByCourseId(course.getId())));
            }
        }
        e.response().json(200, LmsSupport.pageOf(rows.stream().map(LmsAssignmentEndpoints::assignmentView).toList(), page));
    }

    /** 创建（owner/teacher）：courseId/title/submissionType 必填；dueAt/maxScore/allowLate/lessonId 可选。 */
    private static void createAssignment(HttpExchange e, LearnEndpoints.Ctx c) {
        String userId = LearnGuard.userIdOf(e, c.auth());
        JsonNode body = LearnHttpSupport.jsonBody(e);
        String courseId = body.path("courseId").asText(null);
        LearnHttpSupport.requireNonBlank(courseId, "courseId");
        String title = body.path("title").asText(null);
        LearnHttpSupport.requireNonBlank(title, "title");
        String submissionType = LmsSupport.requireEnum(body, "submissionType", LmsSupport.SUBMISSION_TYPE);
        LmsSupport.requireAuthorizableCourse(c, userId, courseId.trim());
        Assignment assignment = new Assignment();
        assignment.setId(UUID.randomUUID().toString());
        assignment.setCourseId(courseId.trim());
        assignment.setLessonId(resolvedLessonId(c, courseId.trim(), body.path("lessonId")));
        assignment.setTitle(title.trim());
        assignment.setDescription(LmsSupport.optionalText(body, "description"));
        assignment.setSubmissionType(submissionType);
        assignment.setDueAt(LmsSupport.parseRfc3339(body, "dueAt"));
        assignment.setMaxScore(LmsSupport.optionalNonNegativeInt(body, "maxScore"));
        assignment.setAllowLate(optionalFlag(body, "allowLate", 0));
        LocalDateTime now = LocalDateTime.now();
        assignment.setUpdatedAt(now);
        assignment.setRev(0);
        assignment.setDeletedAt(null);
        c.data().mapper(AssignmentMapper.class).insert(assignment);
        e.response().json(200, assignmentView(assignment));
    }

    // ---------- 作业更新/删除 ----------

    /** 部分更新（owner/teacher）：rev 乐观锁必填（缺失 400/不一致 409）；字段缺失不动、显式 null 清空。 */
    private static void updateAssignment(HttpExchange e, LearnEndpoints.Ctx c) {
        String userId = LearnGuard.userIdOf(e, c.auth());
        String id = e.request().pathVar("id");
        LearnHttpSupport.requireNonBlank(id, "assignment id");
        Assignment assignment = requireAssignment(c, id);
        LmsSupport.requireAuthorizableCourse(c, userId, assignment.getCourseId());
        JsonNode body = LearnHttpSupport.jsonBody(e);
        int newRev = LmsSupport.requireRev(body, assignment.getRev());
        if (body.has("title")) {
            String newTitle = body.get("title").isTextual() ? body.get("title").asText() : null;
            LearnHttpSupport.requireNonBlank(newTitle, "title");
            assignment.setTitle(newTitle.trim());
        }
        if (body.has("description")) {
            assignment.setDescription(LmsSupport.optionalText(body, "description"));
        }
        if (body.has("submissionType")) {
            assignment.setSubmissionType(LmsSupport.requireEnum(body, "submissionType", LmsSupport.SUBMISSION_TYPE));
        }
        if (body.has("dueAt")) {
            assignment.setDueAt(LmsSupport.parseRfc3339(body, "dueAt"));
        }
        if (body.has("maxScore")) {
            assignment.setMaxScore(LmsSupport.optionalNonNegativeInt(body, "maxScore"));
        }
        if (body.has("allowLate")) {
            assignment.setAllowLate(optionalFlag(body, "allowLate", assignment.getAllowLate() == null ? 0 : assignment.getAllowLate()));
        }
        if (body.has("lessonId")) {
            assignment.setLessonId(resolvedLessonId(c, assignment.getCourseId(), body.path("lessonId")));
        }
        assignment.setRev(newRev);
        assignment.setUpdatedAt(LocalDateTime.now());
        c.data().mapper(AssignmentMapper.class).update(assignment);
        e.response().json(200, assignmentView(assignment));
    }

    /** 软删（deleted_at）：行保留（30 天可恢复口径）；非属主 404。 */
    private static void deleteAssignment(HttpExchange e, LearnEndpoints.Ctx c) {
        String userId = LearnGuard.userIdOf(e, c.auth());
        String id = e.request().pathVar("id");
        LearnHttpSupport.requireNonBlank(id, "assignment id");
        Assignment assignment = requireAssignment(c, id);
        LmsSupport.requireAuthorizableCourse(c, userId, assignment.getCourseId());
        LocalDateTime now = LocalDateTime.now();
        assignment.setDeletedAt(now);
        assignment.setRev(assignment.getRev() + 1);
        assignment.setUpdatedAt(now);
        c.data().mapper(AssignmentMapper.class).update(assignment);
        e.response().noContent();
    }

    // ---------- 提交 ----------

    /** 提交列表：owner/teacher=全量；学生=仅本人（须报名有效）。 */
    private static void listSubmissions(HttpExchange e, LearnEndpoints.Ctx c) {
        String userId = LearnGuard.userIdOf(e, c.auth());
        String assignmentId = e.request().pathVar("id");
        LearnHttpSupport.requireNonBlank(assignmentId, "assignment id");
        Assignment assignment = requireAssignment(c, assignmentId);
        Course course = LmsSupport.requireCourse(c, assignment.getCourseId());
        List<Submission> rows;
        if (LmsSupport.isAuthorizable(c, userId, course)) {
            rows = c.data().mapper(SubmissionMapper.class).listByAssignmentId(assignmentId);
        } else {
            LmsSupport.requireActiveEnrollment(c, assignment.getCourseId(), userId);
            rows = c.data().mapper(SubmissionMapper.class).listByAssignmentId(assignmentId).stream()
                    .filter(x -> userId.equals(x.getUserId()))
                    .toList();
        }
        LmsSupport.Page page = LmsSupport.parsePage(e);
        e.response().json(200, LmsSupport.pageOf(aliveSubmissions(rows).stream()
                .map(LmsAssignmentEndpoints::submissionView).toList(), page));
    }

    /** 提交创建（学生，须报名有效）：version 缺省=现存最大+1（含软删行防 uk 撞号）；
     * 显式 version 命中已有行=幂等回放（同结果 200，uk 幂等语义）；载荷按 submissionType 派生
     * draft（空载荷）/submitted（载荷齐备）；逾期 allow_late=0 → 409。 */
    private static void createSubmission(HttpExchange e, LearnEndpoints.Ctx c) {
        String userId = LearnGuard.userIdOf(e, c.auth());
        String assignmentId = e.request().pathVar("id");
        LearnHttpSupport.requireNonBlank(assignmentId, "assignment id");
        Assignment assignment = requireAssignment(c, assignmentId);
        Enrollment enrollment = LmsSupport.requireActiveEnrollment(c, assignment.getCourseId(), userId);
        JsonNode body = LearnHttpSupport.jsonBody(e);
        SubmissionMapper submissions = c.data().mapper(SubmissionMapper.class);
        LocalDateTime now = LocalDateTime.now();

        // version 决议：显式 version → 幂等回放或按号新建；缺省 → max+1（含软删行，uk 防冲突）
        JsonNode versionNode = body.path("version");
        Integer version = null;
        if (!versionNode.isMissingNode() && !versionNode.isNull()) {
            if (!versionNode.isNumber()) {
                throw new ApiException(ErrorCode.BAD_REQUEST, "version 须为整数");
            }
            version = versionNode.asInt();
            if (version < 1) {
                throw new ApiException(ErrorCode.VALIDATION, "version 须为正整数: " + version);
            }
            Submission replay = submissions.findByAssignmentAndUserAndVersion(assignmentId, userId, version);
            if (replay != null && replay.getDeletedAt() == null) {
                e.response().json(200, submissionView(replay));
                return;
            }
            if (replay != null) {
                throw new ApiException(ErrorCode.CONFLICT, "version 已被软删提交占用: " + version);
            }
        } else {
            version = nextVersion(submissions.listByAssignmentId(assignmentId), userId);
        }

        // 逾期纪律（LRN-07 逾期不可篡改）：due_at 已过且 allow_late=0 → 409
        if (assignment.getDueAt() != null && now.isAfter(assignment.getDueAt())
                && (assignment.getAllowLate() == null || assignment.getAllowLate() != 1)) {
            throw new ApiException(ErrorCode.CONFLICT, "已过截止时间，不接受新提交");
        }

        String contentText = LmsSupport.optionalText(body, "contentText");
        String fileKey = LmsSupport.optionalText(body, "fileKey");
        String url = LmsSupport.optionalText(body, "url");
        boolean hasAnyPayload = contentText != null || fileKey != null || url != null;
        boolean payloadReady = payloadReadyFor(assignment.getSubmissionType(), contentText, fileKey, url, hasAnyPayload);

        Submission submission = new Submission();
        submission.setId(UUID.randomUUID().toString());
        submission.setAssignmentId(assignmentId);
        submission.setEnrollmentId(enrollment.getId());
        submission.setUserId(userId);
        submission.setVersion(version);
        submission.setContentText(contentText);
        submission.setFileKey(fileKey);
        submission.setUrl(url);
        submission.setStatus(payloadReady ? "submitted" : "draft");
        submission.setSubmittedAt(payloadReady ? now : null);
        submission.setScore(null);
        submission.setFeedback(null);
        submission.setGradedBy(null);
        submission.setGradedAt(null);
        submission.setUpdatedAt(now);
        submission.setRev(0);
        submission.setDeletedAt(null);
        submissions.insert(submission);
        e.response().json(200, submissionView(submission));
    }

    // ---------- 批改（成绩录入） ----------

    /** 批改（owner/teacher）：{status: graded|returned, score?, feedback?}；四态不跳态——
     * draft 未提交不可批改（409）、returned 只读（409，重做走新版本 POST）、submitted/graded → graded|returned。
     * graded 必带 score（0..max_score 越界 422）；rev 从宽（optionalRev，对齐 B2 工作流写入惯例）。 */
    private static void gradeSubmission(HttpExchange e, LearnEndpoints.Ctx c) {
        String userId = LearnGuard.userIdOf(e, c.auth());
        String submissionId = e.request().pathVar("id");
        LearnHttpSupport.requireNonBlank(submissionId, "submission id");
        Submission submission = c.data().mapper(SubmissionMapper.class).findById(submissionId);
        if (submission == null || submission.getDeletedAt() != null) {
            throw new ApiException(ErrorCode.NOT_FOUND, "提交不存在: " + submissionId);
        }
        Assignment assignment = requireAssignment(c, submission.getAssignmentId());
        LmsSupport.requireAuthorizableCourse(c, userId, assignment.getCourseId());
        JsonNode body = LearnHttpSupport.jsonBody(e);
        String status = LmsSupport.requireEnum(body, "status", Set.of("graded", "returned"));
        int newRev = LmsSupport.optionalRev(body, submission.getRev());

        String current = submission.getStatus();
        if ("draft".equals(current)) {
            throw new ApiException(ErrorCode.CONFLICT, "未提交的草稿不可批改（四态不跳态）");
        }
        if ("returned".equals(current)) {
            throw new ApiException(ErrorCode.CONFLICT, "已退回提交只读，学生须重新提交（新版本）");
        }
        if ("graded".equals(status)) {
            JsonNode scoreNode = body.path("score");
            if (scoreNode.isMissingNode() || scoreNode.isNull()) {
                throw new ApiException(ErrorCode.BAD_REQUEST, "批改 graded 必须携带 score");
            }
            if (!scoreNode.isNumber()) {
                throw new ApiException(ErrorCode.BAD_REQUEST, "score 须为整数");
            }
            int score = scoreNode.asInt();
            if (score < 0) {
                throw new ApiException(ErrorCode.VALIDATION, "score 不得为负: " + score);
            }
            if (assignment.getMaxScore() != null && score > assignment.getMaxScore()) {
                throw new ApiException(ErrorCode.VALIDATION, "score 不得超过 maxScore=" + assignment.getMaxScore());
            }
            submission.setScore(score);
        }
        submission.setStatus(status);
        submission.setFeedback(LmsSupport.optionalText(body, "feedback"));
        submission.setGradedBy(userId);
        submission.setGradedAt(LocalDateTime.now());
        submission.setRev(newRev);
        submission.setUpdatedAt(LocalDateTime.now());
        c.data().mapper(SubmissionMapper.class).update(submission);
        e.response().json(200, submissionView(submission));
    }

    // ---------- 校验/工具 ----------

    /** 载荷与 submissionType 匹配：text→contentText、file→fileKey、url→url、none→无要求；
     * 带任一载荷但类型必需字段缺失 → 422（显式报错不静默落 draft）。 */
    private static boolean payloadReadyFor(String submissionType, String contentText, String fileKey,
                                           String url, boolean hasAnyPayload) {
        String required = switch (submissionType) {
            case "text" -> contentText;
            case "file" -> fileKey;
            case "url" -> url;
            default -> "";
        };
        if ("none".equals(submissionType)) {
            return true;
        }
        if (required != null && !required.isBlank()) {
            return true;
        }
        if (hasAnyPayload) {
            throw new ApiException(ErrorCode.VALIDATION,
                    "submissionType=" + submissionType + " 缺少必需载荷（contentText/fileKey/url 按型匹配）");
        }
        return false;
    }

    /** 下一版本号：现存行（含软删，uk 防冲突）最大 version+1；无行=1。 */
    private static int nextVersion(List<Submission> rows, String userId) {
        return rows.stream()
                .filter(x -> userId.equals(x.getUserId()))
                .mapToInt(Submission::getVersion)
                .max()
                .orElse(0) + 1;
    }

    /** lessonId 决议：null/空白 → null；存在且属该课程 → id；否则 404（G16 同形）。 */
    private static String resolvedLessonId(LearnEndpoints.Ctx c, String courseId, JsonNode lessonNode) {
        if (lessonNode.isMissingNode() || lessonNode.isNull()) {
            return null;
        }
        String lessonId = lessonNode.isTextual() ? lessonNode.asText() : null;
        if (lessonId == null || lessonId.isBlank()) {
            return null;
        }
        Lesson lesson = c.data().mapper(LessonMapper.class).findById(lessonId.trim());
        if (lesson == null || lesson.getDeletedAt() != null || !courseId.equals(lesson.getCourseId())) {
            throw new ApiException(ErrorCode.NOT_FOUND, "课时不存在: " + lessonId);
        }
        return lesson.getId();
    }

    /** 布尔或 0/1 整数标志（allowLate/shuffleQuestions；LmsSupport.optionalRequired 同型但字段通用）。 */
    static int optionalFlag(JsonNode body, String field, int def) {
        JsonNode node = body.path(field);
        if (node.isMissingNode() || node.isNull()) {
            return def;
        }
        if (node.isBoolean()) {
            return node.asBoolean() ? 1 : 0;
        }
        if (node.isNumber() && (node.asInt() == 0 || node.asInt() == 1)) {
            return node.asInt();
        }
        throw new ApiException(ErrorCode.VALIDATION, field + " 须为布尔或 0/1");
    }

    private static Assignment requireAssignment(LearnEndpoints.Ctx c, String id) {
        Assignment assignment = c.data().mapper(AssignmentMapper.class).findById(id);
        if (assignment == null || assignment.getDeletedAt() != null) {
            throw new ApiException(ErrorCode.NOT_FOUND, "作业不存在: " + id);
        }
        return assignment;
    }

    /** 可见课程集（owner ∪ active 成员课程；同 B2 listCourses 口径）。 */
    static List<Course> visibleCourses(LearnEndpoints.Ctx c, String userId) {
        List<Course> courses = new ArrayList<>(c.data().mapper(CourseMapper.class).listByOwner(userId));
        for (CourseMember member : c.data().mapper(CourseMemberMapper.class).listByUserId(userId)) {
            if (!LmsSupport.alive(member) || !"active".equals(member.getStatus())) {
                continue;
            }
            Course memberCourse = c.data().mapper(CourseMapper.class).findById(member.getCourseId());
            if (memberCourse != null && LmsSupport.alive(memberCourse)
                    && courses.stream().noneMatch(x -> x.getId().equals(memberCourse.getId()))) {
                courses.add(memberCourse);
            }
        }
        return courses.stream().filter(LmsSupport::alive).toList();
    }

    private static List<Assignment> aliveAssignments(List<Assignment> rows) {
        return rows.stream().filter(LmsSupport::alive).toList();
    }

    private static List<Submission> aliveSubmissions(List<Submission> rows) {
        return rows.stream().filter(LmsSupport::alive).toList();
    }

    // ---------- 实体视图（camelCase；时间 RFC3339；软删行不出现） ----------

    static Map<String, Object> assignmentView(Assignment assignment) {
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("id", assignment.getId());
        out.put("courseId", assignment.getCourseId());
        out.put("lessonId", assignment.getLessonId());
        out.put("title", assignment.getTitle());
        out.put("description", assignment.getDescription());
        out.put("submissionType", assignment.getSubmissionType());
        out.put("dueAt", LmsSupport.rfc3339(assignment.getDueAt()));
        out.put("maxScore", assignment.getMaxScore());
        out.put("allowLate", assignment.getAllowLate());
        out.put("updatedAt", LmsSupport.rfc3339(assignment.getUpdatedAt()));
        out.put("rev", assignment.getRev());
        return out;
    }

    static Map<String, Object> submissionView(Submission submission) {
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("id", submission.getId());
        out.put("assignmentId", submission.getAssignmentId());
        out.put("enrollmentId", submission.getEnrollmentId());
        out.put("userId", submission.getUserId());
        out.put("version", submission.getVersion());
        out.put("contentText", submission.getContentText());
        out.put("fileKey", submission.getFileKey());
        out.put("url", submission.getUrl());
        out.put("status", submission.getStatus());
        out.put("submittedAt", LmsSupport.rfc3339(submission.getSubmittedAt()));
        out.put("score", submission.getScore());
        out.put("feedback", submission.getFeedback());
        out.put("gradedBy", submission.getGradedBy());
        out.put("gradedAt", LmsSupport.rfc3339(submission.getGradedAt()));
        out.put("updatedAt", LmsSupport.rfc3339(submission.getUpdatedAt()));
        out.put("rev", submission.getRev());
        return out;
    }
}

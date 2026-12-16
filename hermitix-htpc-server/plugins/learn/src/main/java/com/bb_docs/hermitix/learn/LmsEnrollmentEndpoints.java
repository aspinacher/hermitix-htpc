package com.bb_docs.hermitix.learn;

import com.bb_docs.hermitix.learn.mapper.EnrollmentMapper;
import com.bb_docs.hermitix.learn.mapper.LessonMapper;
import com.bb_docs.hermitix.learn.mapper.LessonProgressMapper;
import com.bb_docs.hermitix.learn.model.Course;
import com.bb_docs.hermitix.learn.model.Enrollment;
import com.bb_docs.hermitix.learn.model.Lesson;
import com.bb_docs.hermitix.learn.model.LessonProgress;
import com.bb_docs.hermitix.learn.service.LearnGuard;
import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import com.bb_docs.hermitix.server.api.http.HttpExchange;
import com.bb_docs.hermitix.server.api.http.Middleware;
import com.bb_docs.hermitix.server.api.http.Router;
import com.fasterxml.jackson.databind.JsonNode;

import java.time.LocalDateTime;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.UUID;

/** G6 LMS · B2 报名/进度组端点（分册1 §3.2 报名/进度组 5 路由；路由全集=卷4 L5.1）：
 * enroll（幂等 uk course_id+user_id）/ enrollments 列表 / 报名状态迁移 / 课时进度 upsert（同步白名单）/ 进度查询。
 *
 * <p>纪律（B2 任务书）：信封 json() 只写 data；G16——未报名/非本人/不存在一律 404 不泄露；
 * 分页 limit/offset；camelCase 请求响应（查询参 courseId/enrollmentId）；时间 RFC3339 带时区（G12）。
 * 进度 upsert 不检 rev（LRN-19 同步白名单 LWW 语义，分册1 §4.3；rev 仍随写递增供对账）。
 * 归档课程停止新报名（409）；completed 报名须服务端校验必修课时全完成（422 missing[]）。 */
final class LmsEnrollmentEndpoints {

    private LmsEnrollmentEndpoints() {
    }

    static void register(Router router, LearnEndpoints.Ctx c) {
        Middleware guard = LearnGuard.guard(c.auth());
        router.post("/api/learn/courses/{id}/enroll", guard, e -> enroll(e, c));
        router.get("/api/learn/enrollments", guard, e -> listEnrollments(e, c));
        router.put("/api/learn/enrollments/{id}", guard, e -> updateEnrollment(e, c));
        router.put("/api/learn/lessons/{id}/progress", guard, e -> upsertProgress(e, c));
        router.get("/api/learn/progress", guard, e -> listProgress(e, c));
    }

    // ---------- 报名 ----------

    /** 报名（幂等 uk course_id+user_id）：重复报名=复活/刷新（status 回 active，进度行保留）。
     *  private 仅 owner；family 开放；shared 仅成员；归档 409 停新报名。 */
    private static void enroll(HttpExchange e, LearnEndpoints.Ctx c) {
        String userId = LearnGuard.userIdOf(e, c.auth());
        String courseId = e.request().pathVar("id");
        LearnHttpSupport.requireNonBlank(courseId, "course id");
        Course course = LmsSupport.requireCourse(c, courseId);
        if (!LmsSupport.canReadCourse(c, userId, course)) {
            throw new ApiException(ErrorCode.NOT_FOUND, "课程不存在: " + courseId);
        }
        // LRN-20 报名门禁（分册1 §4，防深链绕过）：kid 越级课程 → 404 同形（G16）；置于归档检查之前——
        // 对 kid 隐藏的课程与不存在同形，不泄露归档状态；与列表/详情同一判定 helper（构造性同源）
        Integer kidCap = LmsSupport.kidCourseCap(c, userId);
        if (kidCap != null && !LmsSupport.kidCourseVisible(kidCap, LmsSupport.kidLearnRatings(c), course.getId())) {
            throw new ApiException(ErrorCode.NOT_FOUND, "课程不存在: " + courseId);
        }
        if ("archived".equals(course.getStatus())) {
            throw new ApiException(ErrorCode.CONFLICT, "课程已归档，停止新报名");
        }
        EnrollmentMapper enrollments = c.data().mapper(EnrollmentMapper.class);
        Enrollment existing = enrollments.findByCourseAndUser(courseId, userId);
        LocalDateTime now = LocalDateTime.now();
        Enrollment enrollment = new Enrollment();
        enrollment.setId(existing != null ? existing.getId() : UUID.randomUUID().toString());
        enrollment.setCourseId(courseId);
        enrollment.setUserId(userId);
        enrollment.setStatus("active");
        enrollment.setEnrolledAt(existing != null && existing.getEnrolledAt() != null ? existing.getEnrolledAt() : now);
        enrollment.setCompletedAt(null);
        enrollment.setUpdatedAt(now);
        enrollment.setRev(existing != null ? existing.getRev() + 1 : 0);
        enrollment.setDeletedAt(null);
        if (existing == null || existing.getDeletedAt() == null) {
            // 首次=upsert insert 路径；重复=uk 命中 ON DUPLICATE 更新（B1 幂等实证）
            enrollments.upsert(enrollment);
        } else {
            // 复活软删行：upsert 的 ON DUPLICATE 子句不写 deleted_at，改走全量 update
            enrollments.update(enrollment);
        }
        Enrollment saved = enrollments.findByCourseAndUser(courseId, userId);
        e.response().json(200, LmsSupport.enrollmentView(saved != null ? saved : enrollment));
    }

    /** 列表：默认本人报名；courseId 给定且请求者为该课程 owner/teacher 成员 → 全课程报名，否则仅本人。 */
    private static void listEnrollments(HttpExchange e, LearnEndpoints.Ctx c) {
        String userId = LearnGuard.userIdOf(e, c.auth());
        LmsSupport.Page page = LmsSupport.parsePage(e);
        String courseId = e.request().queryParams().get("courseId");
        List<Enrollment> rows;
        if (courseId != null && !courseId.isBlank()) {
            String target = courseId.trim();
            Course course = LmsSupport.requireCourse(c, target);
            boolean courseScope = userId.equals(course.getOwnerUserId()) || LmsSupport.isCourseTeacher(c, target, userId);
            rows = courseScope
                    ? c.data().mapper(EnrollmentMapper.class).listByCourseId(target)
                    : c.data().mapper(EnrollmentMapper.class).listByUserId(userId).stream()
                            .filter(x -> target.equals(x.getCourseId()))
                            .toList();
        } else {
            rows = c.data().mapper(EnrollmentMapper.class).listByUserId(userId);
        }
        List<Map<String, Object>> items = rows.stream()
                .filter(LmsSupport::alive)
                .map(LmsSupport::enrollmentView)
                .toList();
        e.response().json(200, LmsSupport.pageOf(items, page));
    }

    /** 状态迁移：dropped/completed（active 不经本路由）；completed 服务端校验必修课时全完成，
     *  缺失进 missing[] → 422；仅本人（非本人 404）；rev 可选（带值才校验，409）。 */
    private static void updateEnrollment(HttpExchange e, LearnEndpoints.Ctx c) {
        String userId = LearnGuard.userIdOf(e, c.auth());
        String enrollmentId = e.request().pathVar("id");
        LearnHttpSupport.requireNonBlank(enrollmentId, "enrollment id");
        Enrollment enrollment = c.data().mapper(EnrollmentMapper.class).findById(enrollmentId);
        if (enrollment == null || !LmsSupport.alive(enrollment) || !userId.equals(enrollment.getUserId())) {
            throw new ApiException(ErrorCode.NOT_FOUND, "报名不存在: " + enrollmentId);
        }
        JsonNode body = LearnHttpSupport.jsonBody(e);
        String status = LmsSupport.requireEnum(body, "status", Set.of("dropped", "completed"));
        int newRev = LmsSupport.optionalRev(body, enrollment.getRev());
        LocalDateTime now = LocalDateTime.now();
        if ("completed".equals(status)) {
            List<String> missing = incompleteRequiredLessons(c, enrollment);
            if (!missing.isEmpty()) {
                throw new ApiException(ErrorCode.VALIDATION, "存在未完成的必修课时: missing=" + missing);
            }
            enrollment.setCompletedAt(now);
        } else {
            enrollment.setCompletedAt(null);
        }
        enrollment.setStatus(status);
        enrollment.setRev(newRev);
        enrollment.setUpdatedAt(now);
        c.data().mapper(EnrollmentMapper.class).update(enrollment);
        e.response().json(200, LmsSupport.enrollmentView(enrollment));
    }

    private static List<String> incompleteRequiredLessons(LearnEndpoints.Ctx c, Enrollment enrollment) {
        List<Lesson> requiredLessons = c.data().mapper(LessonMapper.class).listByCourseId(enrollment.getCourseId()).stream()
                .filter(LmsSupport::alive)
                .filter(x -> x.getRequired() != null && x.getRequired() == 1)
                .toList();
        List<String> missing = new ArrayList<>();
        for (Lesson lesson : requiredLessons) {
            LessonProgress progress = c.data().mapper(LessonProgressMapper.class)
                    .findByEnrollmentAndLesson(enrollment.getId(), lesson.getId());
            if (progress == null || !LmsSupport.alive(progress) || !"completed".equals(progress.getStatus())) {
                missing.add(lesson.getId());
            }
        }
        return missing;
    }

    // ---------- 课时进度 ----------

    /** 进度 upsert（uk enrollment_id+lesson_id）：三态 not_started/in_progress/completed；
     *  completed 强制 percent=100 + completedAt；not_started 清零；in_progress 保留已有百分比。
     *  未报名/dropped → 404（G16：无报名=无访问）。同步白名单：不检 rev（LWW）。 */
    private static void upsertProgress(HttpExchange e, LearnEndpoints.Ctx c) {
        String userId = LearnGuard.userIdOf(e, c.auth());
        String lessonId = e.request().pathVar("id");
        LearnHttpSupport.requireNonBlank(lessonId, "lesson id");
        Lesson lesson = c.data().mapper(LessonMapper.class).findById(lessonId);
        if (lesson == null || lesson.getDeletedAt() != null) {
            throw new ApiException(ErrorCode.NOT_FOUND, "课时不存在: " + lessonId);
        }
        Enrollment enrollment = c.data().mapper(EnrollmentMapper.class).findByCourseAndUser(lesson.getCourseId(), userId);
        if (enrollment == null || !LmsSupport.alive(enrollment) || "dropped".equals(enrollment.getStatus())) {
            throw new ApiException(ErrorCode.NOT_FOUND, "未报名该课程，无法记录进度");
        }
        JsonNode body = LearnHttpSupport.jsonBody(e);
        String status = LmsSupport.requireEnum(body, "status", LmsSupport.PROGRESS_STATUS);
        Integer percent = LmsSupport.optionalInt(body, "progressPercent");
        if (percent != null && (percent < 0 || percent > 100)) {
            throw new ApiException(ErrorCode.VALIDATION, "progressPercent 须为 0~100: " + percent);
        }
        String positionStr = LmsSupport.optionalText(body, "positionStr");
        LessonProgressMapper progresses = c.data().mapper(LessonProgressMapper.class);
        LessonProgress existing = progresses.findByEnrollmentAndLesson(enrollment.getId(), lessonId);
        LocalDateTime now = LocalDateTime.now();
        LessonProgress progress = new LessonProgress();
        progress.setId(existing != null ? existing.getId() : UUID.randomUUID().toString());
        progress.setEnrollmentId(enrollment.getId());
        progress.setLessonId(lessonId);
        progress.setStatus(status);
        progress.setPositionStr(positionStr);
        switch (status) {
            case "completed" -> {
                progress.setProgressPercent(100);
                progress.setStartedAt(existing != null && existing.getStartedAt() != null ? existing.getStartedAt() : now);
                progress.setCompletedAt(now);
            }
            case "in_progress" -> {
                int keep = percent != null
                        ? percent
                        : existing != null && existing.getProgressPercent() != null ? existing.getProgressPercent() : 0;
                progress.setProgressPercent(keep);
                progress.setStartedAt(existing != null && existing.getStartedAt() != null ? existing.getStartedAt() : now);
                progress.setCompletedAt(null);
            }
            default -> {
                progress.setProgressPercent(0);
                progress.setStartedAt(existing != null ? existing.getStartedAt() : null);
                progress.setCompletedAt(null);
            }
        }
        progress.setUpdatedAt(now);
        progress.setRev(existing != null ? existing.getRev() + 1 : 0);
        progress.setDeletedAt(null);
        progresses.upsert(progress);
        e.response().json(200, LmsSupport.progressView(progress));
    }

    /** 全量进度查询：courseId 或 enrollmentId 至少其一（都带时 enrollmentId 优先）；仅本人报名视角。 */
    private static void listProgress(HttpExchange e, LearnEndpoints.Ctx c) {
        String userId = LearnGuard.userIdOf(e, c.auth());
        LmsSupport.Page page = LmsSupport.parsePage(e);
        Map<String, String> q = e.request().queryParams();
        String enrollmentId = q.get("enrollmentId");
        String courseId = q.get("courseId");
        boolean hasEnrollment = enrollmentId != null && !enrollmentId.isBlank();
        boolean hasCourse = courseId != null && !courseId.isBlank();
        if (!hasEnrollment && !hasCourse) {
            throw new ApiException(ErrorCode.BAD_REQUEST, "courseId 与 enrollmentId 至少一个");
        }
        Enrollment enrollment;
        if (hasEnrollment) {
            enrollment = c.data().mapper(EnrollmentMapper.class).findById(enrollmentId.trim());
            if (enrollment == null || !LmsSupport.alive(enrollment) || !userId.equals(enrollment.getUserId())) {
                throw new ApiException(ErrorCode.NOT_FOUND, "报名不存在: " + enrollmentId);
            }
        } else {
            enrollment = c.data().mapper(EnrollmentMapper.class).findByCourseAndUser(courseId.trim(), userId);
            if (enrollment == null || !LmsSupport.alive(enrollment)) {
                throw new ApiException(ErrorCode.NOT_FOUND, "未报名该课程: " + courseId);
            }
        }
        List<Map<String, Object>> items = c.data().mapper(LessonProgressMapper.class).listByEnrollmentId(enrollment.getId()).stream()
                .filter(LmsSupport::alive)
                .map(LmsSupport::progressView)
                .toList();
        e.response().json(200, LmsSupport.pageOf(items, page));
    }
}

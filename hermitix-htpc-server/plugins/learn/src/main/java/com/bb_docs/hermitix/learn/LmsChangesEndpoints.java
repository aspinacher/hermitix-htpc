package com.bb_docs.hermitix.learn;

import com.bb_docs.hermitix.learn.mapper.ChapterMapper;
import com.bb_docs.hermitix.learn.mapper.CourseMapper;
import com.bb_docs.hermitix.learn.mapper.CourseMemberMapper;
import com.bb_docs.hermitix.learn.mapper.EnrollmentMapper;
import com.bb_docs.hermitix.learn.mapper.LessonMapper;
import com.bb_docs.hermitix.learn.mapper.LessonProgressMapper;
import com.bb_docs.hermitix.learn.mapper.LessonResourceMapper;
import com.bb_docs.hermitix.learn.model.Chapter;
import com.bb_docs.hermitix.learn.model.Course;
import com.bb_docs.hermitix.learn.model.CourseMember;
import com.bb_docs.hermitix.learn.model.Enrollment;
import com.bb_docs.hermitix.learn.model.Lesson;
import com.bb_docs.hermitix.learn.model.LessonProgress;
import com.bb_docs.hermitix.learn.model.LessonResource;
import com.bb_docs.hermitix.learn.service.LearnGuard;
import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import com.bb_docs.hermitix.server.api.http.HttpExchange;
import com.bb_docs.hermitix.server.api.http.Middleware;
import com.bb_docs.hermitix.server.api.http.Router;

import java.time.DateTimeException;
import java.time.LocalDateTime;
import java.time.OffsetDateTime;
import java.time.ZoneId;
import java.time.temporal.ChronoUnit;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.LinkedHashMap;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;

/**
 * LRN-19 增量同步 · 服务端增量 feed（B-16 终裁簇落地，2026-12-16；用户终裁原则=服务端为准+按需下载+无双向同步+无 WS）：
 * GET /api/learn/changes?since=<RFC3339>
 *
 * <p>定位=「客户端从服务端增量下载变化的学习资源」的服务端承载（只读端点：无写、无 outbox、无推送；
 * 进度写入仍走 PUT /api/learn/lessons/{id}/progress，LWW 语义不变）：</p>
 * <ul>
 *   <li>since 省略 → 全量快照（首拉）；给定 → 仅返回 updatedAt > since 的实体（严格大于）；</li>
 *   <li>范围=课程结构四族（course/chapter/lesson/resource）+ 本人课时进度（progress）。
 *       考试/作业/尝试等交易性数据由客户端自建写回，经既有 GET 端点按需拉取，不入本 feed（勿过度设计）；</li>
 *   <li>可见性=与 listCourses 同源（owner ∪ active 成员 + LRN-20 适龄过滤）；不可见=不存在（G16，空集不泄露）；</li>
 *   <li>软删实体（deleted_at 非空，删除端点均同步刷 updatedAt）归 deleted.{type}[] tombstone（id+deletedAt），
 *       客户端镜像按 tombstone 清理本地副本；删课时级联 tombstone 其资源（与 deleteLesson 端点同源）；</li>
 *   <li>cursor=请求开始时刻（秒截断再 −1s 重叠窗）：MySQL TIMESTAMP 秒精度 + 写入往返，严格 > 在边界可能丢写，
 *       −1s 重叠使「重复投递优于丢失」（客户端按 id 幂等 upsert）；cursor 恒 ≥ since，空变更轮询亦推进。</li>
 * </ul>
 *
 * <p>信封纪律：json() 只写 data（宿主包 {code,message,data,traceId}）；视图复用 LmsSupport（camelCase+RFC3339+软删行不入视图）。
 * 路由顺序：/api/learn/changes 静态段与既有路由族零交叠（回归=LearnRouteOrderTest）。</p>
 */
final class LmsChangesEndpoints {

    private LmsChangesEndpoints() {
    }

    static void register(Router router, LearnEndpoints.Ctx c) {
        Middleware guard = LearnGuard.guard(c.auth());
        router.get("/api/learn/changes", guard, e -> changes(e, c));
    }

    private static void changes(HttpExchange e, LearnEndpoints.Ctx c) {
        String userId = LearnGuard.userIdOf(e, c.auth());
        LocalDateTime since = parseSince(e.request().queryParams().get("since"));
        LocalDateTime cursor = LocalDateTime.now().truncatedTo(ChronoUnit.SECONDS).minusSeconds(1);

        // 可达课程集（tombstone 锚点）：owner 全部（含软删）∪ active 成员课程（含软删）——与 listCourses 可见性同源，
        // 差别仅在 tombstone 需覆盖「已删但请求者曾可达」课程（alive 过滤在下方归类阶段）
        Map<String, Course> reachable = new LinkedHashMap<>();
        for (Course course : c.data().mapper(CourseMapper.class).listByOwner(userId)) {
            reachable.put(course.getId(), course);
        }
        for (CourseMember member : c.data().mapper(CourseMemberMapper.class).listByUserId(userId)) {
            if (!LmsSupport.alive(member) || !"active".equals(member.getStatus())) {
                continue;
            }
            Course memberCourse = c.data().mapper(CourseMapper.class).findById(member.getCourseId());
            if (memberCourse != null) {
                reachable.putIfAbsent(memberCourse.getId(), memberCourse);
            }
        }
        // 当前可见课程集（live + kid 过滤；与 listCourses 同判定 helper=构造性同源）
        Integer kidCap = LmsSupport.kidCourseCap(c, userId);
        Map<String, Integer> learnRatings = kidCap == null ? Map.of() : LmsSupport.kidLearnRatings(c);
        Set<String> visible = new LinkedHashSet<>();
        for (Course course : reachable.values()) {
            if (LmsSupport.alive(course) && LmsSupport.kidCourseVisible(kidCap, learnRatings, course.getId())) {
                visible.add(course.getId());
            }
        }

        List<Map<String, Object>> courses = new ArrayList<>();
        List<Map<String, Object>> deletedCourses = new ArrayList<>();
        for (Course course : c.data().mapper(CourseMapper.class).listUpdatedAfter(since)) {
            if (!reachable.containsKey(course.getId())) {
                continue;
            }
            if (course.getDeletedAt() == null) {
                if (visible.contains(course.getId())) {
                    courses.add(LmsSupport.courseView(course));
                }
            } else {
                deletedCourses.add(tombstone(course.getId(), course.getDeletedAt()));
            }
        }

        List<Map<String, Object>> chapters = new ArrayList<>();
        List<Map<String, Object>> deletedChapters = new ArrayList<>();
        for (Chapter chapter : c.data().mapper(ChapterMapper.class).listUpdatedAfter(since)) {
            if (!visible.contains(chapter.getCourseId())) {
                continue;
            }
            if (chapter.getDeletedAt() == null) {
                chapters.add(LmsSupport.chapterView(chapter));
            } else {
                deletedChapters.add(tombstone(chapter.getId(), chapter.getDeletedAt()));
            }
        }

        List<Map<String, Object>> lessons = new ArrayList<>();
        List<Map<String, Object>> deletedLessons = new ArrayList<>();
        for (Lesson lesson : c.data().mapper(LessonMapper.class).listUpdatedAfter(since)) {
            if (!visible.contains(lesson.getCourseId())) {
                continue;
            }
            if (lesson.getDeletedAt() == null) {
                lessons.add(LmsSupport.lessonView(lesson));
            } else {
                deletedLessons.add(tombstone(lesson.getId(), lesson.getDeletedAt()));
            }
        }

        // 资源可见性经 lesson→course 归属映射（可见课程集内课时；映射构建复用 listByCourseId，规模=家庭级）。
        // 软删课时同样入映射：deleteLesson 级联软删其资源，资源 tombstone 必须仍可投递（否则课时删除后资源 tombstone 永久丢失）
        Map<String, String> lessonCourse = new HashMap<>();
        for (String courseId : visible) {
            for (Lesson lesson : c.data().mapper(LessonMapper.class).listByCourseId(courseId)) {
                lessonCourse.put(lesson.getId(), courseId);
            }
        }
        List<Map<String, Object>> resources = new ArrayList<>();
        List<Map<String, Object>> deletedResources = new ArrayList<>();
        for (LessonResource resource : c.data().mapper(LessonResourceMapper.class).listUpdatedAfter(since)) {
            String courseId = lessonCourse.get(resource.getLessonId());
            if (courseId == null) {
                continue;
            }
            if (resource.getDeletedAt() == null) {
                resources.add(LmsSupport.resourceView(resource));
            } else {
                deletedResources.add(tombstone(resource.getId(), resource.getDeletedAt()));
            }
        }

        // 本人进度：报名（alive）→ 进度行（alive ∧ since 过滤）；他人进度天然隔离（enrollment.userId=请求者）
        List<Map<String, Object>> progress = new ArrayList<>();
        for (Enrollment enrollment : c.data().mapper(EnrollmentMapper.class).listByUserId(userId)) {
            if (!LmsSupport.alive(enrollment)) {
                continue;
            }
            for (LessonProgress row : c.data().mapper(LessonProgressMapper.class).listByEnrollmentId(enrollment.getId())) {
                if (!LmsSupport.alive(row)) {
                    continue;
                }
                if (since != null && (row.getUpdatedAt() == null || !row.getUpdatedAt().isAfter(since))) {
                    continue;
                }
                progress.add(LmsSupport.progressView(row));
            }
        }

        Map<String, Object> deleted = new LinkedHashMap<>();
        deleted.put("courses", deletedCourses);
        deleted.put("chapters", deletedChapters);
        deleted.put("lessons", deletedLessons);
        deleted.put("resources", deletedResources);

        Map<String, Object> data = new LinkedHashMap<>();
        data.put("since", since == null ? null : LmsSupport.rfc3339(since));
        data.put("cursor", LmsSupport.rfc3339(cursor));
        data.put("courses", courses);
        data.put("chapters", chapters);
        data.put("lessons", lessons);
        data.put("resources", resources);
        data.put("progress", progress);
        data.put("deleted", deleted);
        e.response().json(200, data);
    }

    // ---------- 工具 ----------

    /** since 查询参解析（G12：RFC3339 带时区）；缺失/空白 → null（全量快照）；非法 → 400。 */
    private static LocalDateTime parseSince(String raw) {
        if (raw == null || raw.isBlank()) {
            return null;
        }
        try {
            return OffsetDateTime.parse(raw.trim()).atZoneSameInstant(ZoneId.systemDefault()).toLocalDateTime();
        } catch (DateTimeException malformed) {
            throw new ApiException(ErrorCode.BAD_REQUEST, "since 须为 RFC3339 带时区格式: " + raw);
        }
    }

    private static Map<String, Object> tombstone(String id, LocalDateTime deletedAt) {
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("id", id);
        out.put("deletedAt", LmsSupport.rfc3339(deletedAt));
        return out;
    }
}

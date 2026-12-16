package com.bb_docs.hermitix.learn;

import com.bb_docs.hermitix.learn.mapper.CourseMapper;
import com.bb_docs.hermitix.learn.mapper.CourseMemberMapper;
import com.bb_docs.hermitix.learn.mapper.EnrollmentMapper;
import com.bb_docs.hermitix.learn.mapper.LessonProgressMapper;
import com.bb_docs.hermitix.learn.service.LearnGuard;
import com.bb_docs.hermitix.learn.model.Answer;
import com.bb_docs.hermitix.learn.model.Assignment;
import com.bb_docs.hermitix.learn.model.Attempt;
import com.bb_docs.hermitix.learn.model.Chapter;
import com.bb_docs.hermitix.learn.model.Course;
import com.bb_docs.hermitix.learn.model.CourseMember;
import com.bb_docs.hermitix.learn.model.Enrollment;
import com.bb_docs.hermitix.learn.model.Exam;
import com.bb_docs.hermitix.learn.model.Lesson;
import com.bb_docs.hermitix.learn.model.LessonProgress;
import com.bb_docs.hermitix.learn.model.LessonResource;
import com.bb_docs.hermitix.learn.model.Question;
import com.bb_docs.hermitix.learn.model.Submission;
import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import com.bb_docs.hermitix.server.api.http.HttpExchange;
import com.bb_docs.hermitix.server.api.security.Principal;
import com.bb_docs.hermitix.server.api.spi.AuthService;
import com.bb_docs.hermitix.server.api.spi.ParentalGovernance;
import com.fasterxml.jackson.core.JsonProcessingException;
import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;

import java.time.DateTimeException;
import java.time.LocalDate;
import java.time.LocalDateTime;
import java.time.OffsetDateTime;
import java.time.ZoneId;
import java.time.format.DateTimeParseException;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.Set;
import java.util.stream.Collectors;

/** LMS 端点层共用工具（G6 B2；与 LearnHttpSupport/LearnEndpoints 同口径）：分页 limit/offset、
 * RFC3339 时间（G12 修订）、rev 乐观锁（G10 修订）、G16 归属 404、枚举校验、实体视图（camelCase）。
 * <p>信封纪律（fe-fm 批教训）：handler 一律 e.response().json(200, data) 只写 data（宿主统一包
 * {code,message,data,traceId}）；错误消息经 ApiException → 宿主信封顶层 message；数据字段禁顶层散放，
 * 误读 body.X 会被 200 掩盖成静默空态。</p> */
final class LmsSupport {

    /** 枚举集（分册1 §2.1 E01~E06 / V5 DDL 注释口径）。 */
    static final Set<String> COURSE_STATUS = Set.of("draft", "published", "archived");
    static final Set<String> VISIBILITY = Set.of("private", "family", "shared");
    static final Set<String> LESSON_KIND = Set.of("reading", "video", "audio", "quiz", "assignment", "exam", "external");
    static final Set<String> RESOURCE_DOMAIN = Set.of("media", "vision", "music", "book", "learn", "office", "external");
    static final Set<String> RESOURCE_ROLE = Set.of("primary", "supplementary", "reference");
    static final Set<String> ENROLLMENT_STATUS = Set.of("active", "completed", "dropped");
    static final Set<String> PROGRESS_STATUS = Set.of("not_started", "in_progress", "completed");
    /** 发布校验（missing[]）必须携带资源引用的课时 kind（video/audio/external 无资源引用无学习意义）。 */
    static final Set<String> RESOURCE_REQUIRED_KIND = Set.of("video", "audio", "external");
    /** LRN-01 难度三值（learn_course.difficulty；V6 迁移；全库英文枚举一致口径）。 */
    static final Set<String> DIFFICULTY = Set.of("beginner", "intermediate", "advanced");
    /** LRN-01 分类/标签限量（防滥用口径；端点层校验，V6）。 */
    static final int CATEGORY_MAX_LENGTH = 64;
    static final int TAGS_MAX_COUNT = 20;
    static final int TAG_MAX_LENGTH = 32;

    // ---------- G6 B3 枚举集（V5 DDL 注释口径：E07~E12/E17） ----------

    /** 作业提交形态四值（learn_assignment.submission_type）。 */
    static final Set<String> SUBMISSION_TYPE = Set.of("text", "file", "url", "none");
    /** 提交四态（learn_submission.status）：draft/submitted/graded/returned；四态不跳态（LRN-07）。 */
    static final Set<String> SUBMISSION_STATUS = Set.of("draft", "submitted", "graded", "returned");
    /** 考题六值（learn_question.kind）：前四值客观题（自动评分），后两值主观题（人工）。 */
    static final Set<String> QUESTION_KIND = Set.of("single_choice", "multi_choice", "true_false", "fill_blank", "short_answer", "essay");
    /** 客观题集（交卷自动评分一致率 100% 口径，LRN-08）。 */
    static final Set<String> QUESTION_OBJECTIVE_KIND = Set.of("single_choice", "multi_choice", "true_false", "fill_blank");
    /** 尝试四态（learn_attempt.status）：in_progress/submitted/graded/expired。 */
    static final Set<String> ATTEMPT_STATUS = Set.of("in_progress", "submitted", "graded", "expired");
    /** 答卷下发集（防泄题，卷4b §L5.3/分册1 §3.3）：answer_json 仅在 attempt.status ∈ 此集后对考生下发。 */
    static final Set<String> ATTEMPT_REVIEWABLE = Set.of("submitted", "graded", "expired");
    /** 课程成员角色（learn_course_member.role；owner 为课程隐式角色，不经成员路由指派）。 */
    static final Set<String> MEMBER_ROLE = Set.of("teacher", "student");
    /** 课程成员状态三态（learn_course_member.status）。 */
    static final Set<String> MEMBER_STATUS = Set.of("invited", "active", "removed");

    private LmsSupport() {
    }

    // ---------- 分页（music/book 新约定：limit 默认 50 clamp 1..500 + offset → {items,limit,offset}） ----------

    record Page(int limit, int offset) {
    }

    static Page parsePage(HttpExchange e) {
        Map<String, String> q = e.request().queryParams();
        int limit = clamp(intOf(q.get("limit"), 50), 1, 500);
        int offset = Math.max(0, intOf(q.get("offset"), 0));
        return new Page(limit, offset);
    }

    static Map<String, Object> pageOf(List<?> items, Page page) {
        List<?> slice = items.size() <= page.offset()
                ? List.of()
                : items.subList(page.offset(), Math.min(items.size(), page.offset() + page.limit()));
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("items", slice);
        out.put("limit", page.limit());
        out.put("offset", page.offset());
        return out;
    }

    /** 整数查询参解析（DocsEndpoints.intOf 同惯例：非法/缺失回默认，limit 由 clamp 收口）。 */
    static int intOf(String value, int def) {
        if (value == null || value.isBlank()) {
            return def;
        }
        try {
            return Integer.parseInt(value.trim());
        } catch (NumberFormatException malformed) {
            return def;
        }
    }

    static int clamp(int value, int min, int max) {
        return Math.max(min, Math.min(max, value));
    }

    // ---------- 时间（G12 修订：新端点一律 RFC3339 带时区；既有 11 路由不动） ----------

    static String rfc3339(LocalDateTime time) {
        return time == null ? null : time.atZone(ZoneId.systemDefault()).toOffsetDateTime().toString();
    }

    /** RFC3339 入参解析（G12 修订：新端点时间一律带时区）；缺失/null/空白 → null（清空语义）；非法 400。 */
    static LocalDateTime parseRfc3339(JsonNode body, String field) {
        JsonNode node = body.path(field);
        if (node.isMissingNode() || node.isNull()) {
            return null;
        }
        if (!node.isTextual()) {
            throw new ApiException(ErrorCode.BAD_REQUEST, field + " 须为 RFC3339 字符串（带时区）");
        }
        String text = node.asText().trim();
        if (text.isEmpty()) {
            return null;
        }
        try {
            return OffsetDateTime.parse(text).atZoneSameInstant(ZoneId.systemDefault()).toLocalDateTime();
        } catch (DateTimeException malformed) {
            throw new ApiException(ErrorCode.BAD_REQUEST, field + " 须为 RFC3339 带时区格式: " + text);
        }
    }

    // ---------- rev 乐观锁（G10 修订；卷4 L5.1：PUT 带 rev 入参，不一致 409） ----------

    /** 结构实体 PUT 强制 rev（course/chapter/lesson）：缺失 400、不一致 409；返回新 rev = 当前+1。 */
    static int requireRev(JsonNode body, Integer current) {
        if (body == null || !body.has("rev") || body.get("rev").isNull()) {
            throw new ApiException(ErrorCode.BAD_REQUEST, "缺少 rev（乐观锁必填）");
        }
        return checkRev(body.get("rev"), current);
    }

    /** 报名 PUT 可选 rev（卷4 L5.1 该路由错误码表未列 409，从宽：仅带值时校验）；返回新 rev。 */
    static int optionalRev(JsonNode body, Integer current) {
        if (body == null || !body.has("rev") || body.get("rev").isNull()) {
            return current == null ? 1 : current + 1;
        }
        return checkRev(body.get("rev"), current);
    }

    private static int checkRev(JsonNode revNode, Integer current) {
        if (!revNode.isNumber() || revNode.asInt() < 0) {
            throw new ApiException(ErrorCode.BAD_REQUEST, "rev 须为非负整数");
        }
        int expected = current == null ? -1 : current;
        if (revNode.asInt() != expected) {
            throw new ApiException(ErrorCode.CONFLICT, "rev 冲突：当前 rev=" + expected + "，请求 rev=" + revNode.asInt());
        }
        return expected + 1;
    }

    // ---------- G16 归属/可见性：非属主/不存在一律 404（LearnEndpoints 类注口径；403 泄露 id 有效性故不采） ----------

    static Course requireCourse(LearnEndpoints.Ctx c, String id) {
        Course course = c.data().mapper(CourseMapper.class).findById(id);
        if (course == null || course.getDeletedAt() != null) {
            throw new ApiException(ErrorCode.NOT_FOUND, "课程不存在: " + id);
        }
        return course;
    }

    /** 仅属主（课程结构写/状态迁移）：非属主等价不存在 → 404（消息与不存在同形，不泄露存在性）。 */
    static Course requireOwnedCourse(LearnEndpoints.Ctx c, String userId, String id) {
        Course course = requireCourse(c, id);
        if (!userId.equals(course.getOwnerUserId())) {
            throw new ApiException(ErrorCode.NOT_FOUND, "课程不存在: " + id);
        }
        return course;
    }

    /** 读可见性（分册1 §3.3）：owner 全权；非属主 family 开放 / shared 仅 active 成员 / private 404。
     *  status 不设门槛（draft 对成员可见支撑 teacher 备课工作流；private 才是保密边界）。 */
    static boolean canReadCourse(LearnEndpoints.Ctx c, String userId, Course course) {
        if (userId.equals(course.getOwnerUserId())) {
            return true;
        }
        if ("family".equals(course.getVisibility())) {
            return true;
        }
        return "shared".equals(course.getVisibility()) && isCourseMember(c, course.getId(), userId);
    }

    static Course requireVisibleCourse(LearnEndpoints.Ctx c, String userId, String id) {
        Course course = requireCourse(c, id);
        if (!canReadCourse(c, userId, course)) {
            throw new ApiException(ErrorCode.NOT_FOUND, "课程不存在: " + id);
        }
        return course;
    }

    static boolean isCourseMember(LearnEndpoints.Ctx c, String courseId, String userId) {
        CourseMember member = c.data().mapper(CourseMemberMapper.class).findByCourseAndUser(courseId, userId);
        return member != null && member.getDeletedAt() == null && "active".equals(member.getStatus());
    }

    static boolean isCourseTeacher(LearnEndpoints.Ctx c, String courseId, String userId) {
        CourseMember member = c.data().mapper(CourseMemberMapper.class).findByCourseAndUser(courseId, userId);
        return member != null && member.getDeletedAt() == null && "active".equals(member.getStatus())
                && "teacher".equals(member.getRole());
    }

    /** 内容作者权限（分册1 §3.3）：owner 全权 / teacher 录内容+批改；student 仅学习+提交。 */
    static boolean isAuthorizable(LearnEndpoints.Ctx c, String userId, Course course) {
        return userId.equals(course.getOwnerUserId()) || isCourseTeacher(c, course.getId(), userId);
    }

    /** 作者侧课程校验：非 owner 非 active teacher → 404（G16：消息同形不泄露存在性）。 */
    static Course requireAuthorizableCourse(LearnEndpoints.Ctx c, String userId, String courseId) {
        Course course = requireCourse(c, courseId);
        if (!isAuthorizable(c, userId, course)) {
            throw new ApiException(ErrorCode.NOT_FOUND, "课程不存在: " + courseId);
        }
        return course;
    }

    /** 学习者报名校验（作业提交/考试尝试前置）：未报名/dropped → 404（G16 口径，同 upsertProgress）。 */
    static Enrollment requireActiveEnrollment(LearnEndpoints.Ctx c, String courseId, String userId) {
        Enrollment enrollment = c.data().mapper(EnrollmentMapper.class).findByCourseAndUser(courseId, userId);
        if (enrollment == null || enrollment.getDeletedAt() != null || "dropped".equals(enrollment.getStatus())) {
            throw new ApiException(ErrorCode.NOT_FOUND, "未报名该课程: " + courseId);
        }
        return enrollment;
    }

    // ---------- LRN-20 课程适龄过滤（服务端单源；分册1 §2 案 A/§4，实施批 2026-12-16） ----------

    /** content_rating 域常量（课程分级挂载 itemId=courseId；ParentalEndpoints 域闭集同款口径）。 */
    static final String PARENTAL_DOMAIN_LEARN = "learn";

    /**
     * kid 课程过滤 cap（过滤判定单点 helper，分册1 §4）：请求者为在管儿童（family_child active）∧ 治理生效
     * → effectiveChildAgeCap（策略 maxAgeRating；null=不限）；否则 null=不过滤（admin/守护人/普通用户全量）。
     *
     * <p>fail-open 全口径（批准提案②/G6 误拦截 0）：SPI 缺失（Ctx.parental=null，防御降级）/非在管儿童/
     * 无策略行/enabled=false/maxAgeRating=null 一律 null；SPI 运行期异常防御 fail-open（宁可漏不可误拦）。</p>
     */
    static Integer kidCourseCap(LearnEndpoints.Ctx c, String userId) {
        ParentalGovernance governance = c.parental();
        if (governance == null || userId == null || userId.isBlank()) {
            return null;
        }
        try {
            if (!governance.isManagedChild(userId)) {
                return null;
            }
            return governance.effectiveChildAgeCap(userId);
        } catch (RuntimeException failure) {
            return null; // 硬依赖下不应发生；防御 fail-open（分册1 §6）
        }
    }

    /**
     * content_rating(domain=learn) 全量小表 → itemId→ageRating（单请求内一次构建复用，分册1 §4；
     * 家长人工设定规模，COM-12 分册1 §4.2 同口径）。cap=null 路径不触发本查询（非 kid 零开销）。
     * fail-open：SPI 缺失/异常 → 空映射（未分级口径=全可见）。
     */
    static Map<String, Integer> kidLearnRatings(LearnEndpoints.Ctx c) {
        ParentalGovernance governance = c.parental();
        if (governance == null) {
            return Map.of();
        }
        try {
            Map<String, Integer> ratings = governance.ageRatings(PARENTAL_DOMAIN_LEARN);
            return ratings == null ? Map.of() : ratings;
        } catch (RuntimeException failure) {
            return Map.of(); // 防御 fail-open（宁可漏不可误拦）
        }
    }

    /**
     * 越级判定（三门禁共用同一判定=构造性同源）：cap=null 全可见；未分级（无分级行）可见；
     * ageRating≤cap 可见；ageRating>cap 越级（列表过滤/详情 404/enroll 门禁同口径）。
     * kid 自有课程不豁免（列表统一可见性规则，口径决策登记索引 §6）。
     */
    static boolean kidCourseVisible(Integer cap, Map<String, Integer> learnRatings, String courseId) {
        if (cap == null) {
            return true;
        }
        Integer rating = learnRatings.get(courseId);
        return rating == null || rating <= cap;
    }

    // ---------- LRN-10 课时口径共享 helper（L2 批；课程列表与督导端点同函数调用=构造性同源双读差 0） ----------

    /**
     * 已完成课时数（enrollment alive ∧ lessonIds=alive 课时集 ∧ progress alive ∧ status=completed；
     * LRN-10 分册2 §1 课时口径）。LmsCourseEndpoints 课程列表（completedLessons）与
     * LmsSupervisionEndpoints 督导端点（lessons 面板）同函数调用——同源双读差=0 构造性保证。
     * 无报名/软删报名 → 0（与课程列表口径一致：进度挂报名关系）。
     */
    static int completedLessonCount(LearnEndpoints.Ctx c, String courseId, String userId, List<Lesson> lessons) {
        Enrollment enrollment = c.data().mapper(EnrollmentMapper.class).findByCourseAndUser(courseId, userId);
        if (enrollment == null || !LmsSupport.alive(enrollment) || lessons.isEmpty()) {
            return 0;
        }
        Set<String> lessonIds = lessons.stream().map(Lesson::getId).collect(Collectors.toSet());
        return (int) c.data().mapper(LessonProgressMapper.class).listByEnrollmentId(enrollment.getId()).stream()
                .filter(LmsSupport::alive)
                .filter(p -> lessonIds.contains(p.getLessonId()) && "completed".equals(p.getStatus()))
                .count();
    }

    // ---------- LRN-09 成绩簿共享 helper（实施批；与 LRN-10 督导端点同表同源=构造性双读差 0） ----------

    /**
     * 考试最高分=graded 尝试分最大值（LRN-09 默认「最高」口径，卷3 原文；LMS §7.2#2 未决——仅取口径值，
     * 不聚合争议综合口径，产品复核标注）。LmsSupervisionEndpoints 考试面板与 LmsGradebookEndpoints
     * 成绩簿同函数调用=构造性同源双读差 0。入参集=alive 尝试组（分组过滤在 LmsSupervisionEndpoints.
     * attemptsByExam）；无 graded 或 score 全 null → null。
     */
    static Integer bestGradedScore(List<Attempt> attempts) {
        Integer best = null;
        for (Attempt attempt : attempts) {
            if (attempt == null) {
                continue;
            }
            if ("graded".equals(attempt.getStatus()) && attempt.getScore() != null
                    && (best == null || attempt.getScore() > best)) {
                best = attempt.getScore();
            }
        }
        return best;
    }

    /**
     * 最高分尝试的评分时间=达成 bestScore 的 graded 尝试 updatedAt（LmsAttemptEndpoints 评分写
     * updatedAt=now；入参组按 attemptNo 升序——同分取首个=最早尝试）。bestScore null → null。
     */
    static LocalDateTime bestGradedAt(List<Attempt> attempts, Integer bestScore) {
        if (bestScore == null) {
            return null;
        }
        for (Attempt attempt : attempts) {
            if (attempt != null && "graded".equals(attempt.getStatus()) && bestScore.equals(attempt.getScore())) {
                return attempt.getUpdatedAt();
            }
        }
        return null;
    }

    /** SPI 缺失防御（硬依赖下生产不可达；fail-closed——scope 无法判定则不放行督导数据；LRN-09/LRN-10 共用）。 */
    static ParentalGovernance requireGovernance(LearnEndpoints.Ctx c) {
        ParentalGovernance governance = c.parental();
        if (governance == null) {
            throw new ApiException(ErrorCode.INTERNAL, "家长治理服务不可用");
        }
        return governance;
    }

    /** 当前主体（attr 优先=测试预置；回落 guard ScopedValue 绑定；无则 401——ParentalEndpoints.principalOf 同口径；LRN-09/LRN-10 共用）。 */
    static Principal principalOf(HttpExchange e, AuthService auth) {
        Principal principal = e.attr(LearnGuard.PRINCIPAL_ATTR, Principal.class);
        if (principal == null && auth != null) {
            principal = auth.current();
        }
        if (principal == null) {
            throw ApiException.unauthorized("当前请求未认证");
        }
        return principal;
    }

    /** 查询日期参数：ISO（yyyy-MM-dd）；缺省=默认值；非法格式 422（GET /api/parental/usage 先例同口径；LRN-09/LRN-10 共用）。 */
    static LocalDate requireQueryDate(HttpExchange e, String name, LocalDate def) {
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
    // ---------- 软删过滤谓词（B1 mapper 为通用 CRUD，软删策略在端点层） ----------

    static boolean alive(Course row) { return row.getDeletedAt() == null; }
    static boolean alive(Chapter row) { return row.getDeletedAt() == null; }
    static boolean alive(Lesson row) { return row.getDeletedAt() == null; }
    static boolean alive(LessonResource row) { return row.getDeletedAt() == null; }
    static boolean alive(Enrollment row) { return row.getDeletedAt() == null; }
    static boolean alive(LessonProgress row) { return row.getDeletedAt() == null; }
    static boolean alive(CourseMember row) { return row.getDeletedAt() == null; }
    static boolean alive(Assignment row) { return row.getDeletedAt() == null; }
    static boolean alive(Submission row) { return row.getDeletedAt() == null; }
    static boolean alive(Exam row) { return row.getDeletedAt() == null; }
    static boolean alive(Question row) { return row.getDeletedAt() == null; }
    static boolean alive(Attempt row) { return row.getDeletedAt() == null; }
    static boolean alive(Answer row) { return row.getDeletedAt() == null; }

    // ---------- 枚举/字段校验（camelCase 请求体） ----------

    /** 必填枚举：缺失 400、非法 422。 */
    static String requireEnum(JsonNode body, String field, Set<String> allowed) {
        JsonNode node = body.path(field);
        String value = node.isTextual() ? node.asText() : null;
        if (value == null || value.isBlank()) {
            throw new ApiException(ErrorCode.BAD_REQUEST, "缺少 " + field);
        }
        if (!allowed.contains(value)) {
            throw new ApiException(ErrorCode.VALIDATION, field + " 取值非法: " + value + "（允许 " + String.join("/", allowed) + "）");
        }
        return value;
    }

    /** 可选枚举：缺失回默认；带值非法 422。 */
    static String optionalEnum(JsonNode body, String field, Set<String> allowed, String def) {
        JsonNode node = body.path(field);
        if (node.isMissingNode() || node.isNull()) {
            return def;
        }
        String value = node.isTextual() ? node.asText() : null;
        if (value == null || !allowed.contains(value)) {
            throw new ApiException(ErrorCode.VALIDATION, field + " 取值非法（允许 " + String.join("/", allowed) + "）");
        }
        return value;
    }

    /** 可选文本：缺失/显式 null → null（部分更新语义=清空）。 */
    static String optionalText(JsonNode body, String field) {
        JsonNode node = body.path(field);
        if (node.isMissingNode() || node.isNull()) {
            return null;
        }
        return node.isTextual() ? node.asText() : null;
    }

    /** 可选 JSON 文档文本（optionsJson/answerJson/responseJson 类 TEXT 列承载 JSON 文档）：
     * 字符串原样；对象/数组紧凑序列化为字符串；数字/布尔转文本；缺失/显式 null → null。 */
    static String optionalJsonText(JsonNode body, String field) {
        JsonNode node = body.path(field);
        if (node.isMissingNode() || node.isNull()) {
            return null;
        }
        if (node.isTextual()) {
            return node.asText();
        }
        if (node.isObject() || node.isArray()) {
            return node.toString();
        }
        if (node.isNumber() || node.isBoolean()) {
            return node.asText();
        }
        return null;
    }

    /** 可选整数：缺失 → null；非数字 400。 */
    static Integer optionalInt(JsonNode body, String field) {
        JsonNode node = body.path(field);
        if (node.isMissingNode() || node.isNull()) {
            return null;
        }
        if (!node.isNumber()) {
            throw new ApiException(ErrorCode.BAD_REQUEST, field + " 须为整数");
        }
        return node.asInt();
    }

    /** 可选非负整数（分钟/序号类）：负值 422。 */
    static Integer optionalNonNegativeInt(JsonNode body, String field) {
        Integer value = optionalInt(body, field);
        if (value != null && value < 0) {
            throw new ApiException(ErrorCode.VALIDATION, field + " 不得为负: " + value);
        }
        return value;
    }

    /** required 标志：接受布尔或 0/1 整数；缺失回默认。 */
    static int optionalRequired(JsonNode body, int def) {
        JsonNode node = body.path("required");
        if (node.isMissingNode() || node.isNull()) {
            return def;
        }
        if (node.isBoolean()) {
            return node.asBoolean() ? 1 : 0;
        }
        if (node.isNumber() && (node.asInt() == 0 || node.asInt() == 1)) {
            return node.asInt();
        }
        throw new ApiException(ErrorCode.VALIDATION, "required 须为布尔或 0/1");
    }

    /** 关键词匹配（课程列表 q）：title/description/subject 不区分大小写 contains。 */
    static boolean matchesKeyword(Course course, String keyword) {
        String needle = keyword.trim().toLowerCase(Locale.ROOT);
        return contains(course.getTitle(), needle)
                || contains(course.getDescription(), needle)
                || contains(course.getSubject(), needle);
    }

    private static boolean contains(String value, String needle) {
        return value != null && value.toLowerCase(Locale.ROOT).contains(needle);
    }

    // ---------- LRN-01 分类/标签/难度（V6 迁移；标签=TEXT 列承载 JSON 数组文档，Question.optionsJson 同款形态） ----------

    /** tags 读写共用 mapper（单实例线程安全；Jackson ObjectMapper 官方口径）。 */
    private static final ObjectMapper TAGS_JSON = new ObjectMapper();

    /** 可选分类（自由短文本）：缺失/null/空白 → null（清空语义）；trim 后返回；超长 422（V6 category ≤64）。 */
    static String optionalCategory(JsonNode body, String field) {
        String value = optionalText(body, field);
        if (value == null) {
            return null;
        }
        String trimmed = value.trim();
        if (trimmed.isEmpty()) {
            return null;
        }
        if (trimmed.length() > CATEGORY_MAX_LENGTH) {
            throw new ApiException(ErrorCode.VALIDATION, field + " 长度不得超过 " + CATEGORY_MAX_LENGTH);
        }
        return trimmed;
    }

    /** 可选标签列表（JSON 数组、字符串元素）：缺失/null → null（清空语义）；非数组 400、
     *  元素非字符串 400、元素空白/超量/超长 422；trim+去重保序（写入前归一，读取不再归一）。 */
    static List<String> optionalTagList(JsonNode body, String field) {
        JsonNode node = body.path(field);
        if (node.isMissingNode() || node.isNull()) {
            return null;
        }
        if (!node.isArray()) {
            throw new ApiException(ErrorCode.BAD_REQUEST, field + " 须为字符串数组");
        }
        if (node.size() > TAGS_MAX_COUNT) {
            throw new ApiException(ErrorCode.VALIDATION, field + " 不得超过 " + TAGS_MAX_COUNT + " 个标签");
        }
        List<String> tags = new ArrayList<>();
        for (JsonNode element : node) {
            if (!element.isTextual()) {
                throw new ApiException(ErrorCode.BAD_REQUEST, field + " 元素须为字符串");
            }
            String tag = element.asText().trim();
            if (tag.isEmpty()) {
                throw new ApiException(ErrorCode.VALIDATION, field + " 元素不得为空白");
            }
            if (tag.length() > TAG_MAX_LENGTH) {
                throw new ApiException(ErrorCode.VALIDATION, field + " 单标签长度不得超过 " + TAG_MAX_LENGTH);
            }
            if (!tags.contains(tag)) {
                tags.add(tag);
            }
        }
        return tags;
    }

    /** 标签列表 → 存储串（JSON 紧凑数组）；空集/null → null（无标签存 NULL 不存空数组）。 */
    static String serializeTags(List<String> tags) {
        if (tags == null || tags.isEmpty()) {
            return null;
        }
        try {
            return TAGS_JSON.writeValueAsString(tags);
        } catch (JsonProcessingException failure) {
            throw new ApiException(ErrorCode.INTERNAL, "tags 序列化失败");
        }
    }

    /** 存储串 → 标签列表（视图/过滤共用）：null/空白/非法 JSON/非数组 → 空列表（防御 fail-open：坏行不阻断列表）。 */
    static List<String> parseTags(String tagsJson) {
        if (tagsJson == null || tagsJson.isBlank()) {
            return List.of();
        }
        try {
            JsonNode node = TAGS_JSON.readTree(tagsJson);
            if (!node.isArray()) {
                return List.of();
            }
            List<String> tags = new ArrayList<>();
            for (JsonNode element : node) {
                if (element.isTextual() && !element.asText().isBlank()) {
                    tags.add(element.asText());
                }
            }
            return tags;
        } catch (JsonProcessingException malformed) {
            return List.of();
        }
    }

    /** 分类过滤命中（列表 category 参）：trim 后不区分大小写全等；课程无分类永不命中。 */
    static boolean matchesCategory(Course course, String category) {
        if (course.getCategory() == null) {
            return false;
        }
        return course.getCategory().trim().equalsIgnoreCase(category.trim());
    }

    /** 标签过滤命中（列表 tag 参）：课程标签列表任一命中（trim 后不区分大小写全等；非子串）。 */
    static boolean matchesTag(Course course, String tag) {
        String needle = tag.trim();
        return parseTags(course.getTags()).stream().anyMatch(x -> x.equalsIgnoreCase(needle));
    }

    // ---------- 实体视图（camelCase；时间 RFC3339 带时区；软删行不出现在任何视图） ----------

    static Map<String, Object> courseView(Course course) {
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("id", course.getId());
        out.put("ownerUserId", course.getOwnerUserId());
        out.put("title", course.getTitle());
        out.put("subtitle", course.getSubtitle());
        out.put("description", course.getDescription());
        out.put("coverKey", course.getCoverKey());
        out.put("subject", course.getSubject());
        out.put("gradeLevel", course.getGradeLevel());
        // LRN-01 分类/标签/难度（V6）：tags 解析为字符串数组下发（存储=JSON 数组串）；未设置一律 null/[]
        out.put("category", course.getCategory());
        out.put("tags", parseTags(course.getTags()));
        out.put("difficulty", course.getDifficulty());
        out.put("status", course.getStatus());
        out.put("visibility", course.getVisibility());
        out.put("estimatedMinutes", course.getEstimatedMinutes());
        out.put("publishedAt", rfc3339(course.getPublishedAt()));
        out.put("createdAt", rfc3339(course.getCreatedAt()));
        out.put("updatedAt", rfc3339(course.getUpdatedAt()));
        out.put("rev", course.getRev());
        return out;
    }

    static Map<String, Object> chapterView(Chapter chapter) {
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("id", chapter.getId());
        out.put("courseId", chapter.getCourseId());
        out.put("title", chapter.getTitle());
        out.put("sortIndex", chapter.getSortIndex());
        out.put("updatedAt", rfc3339(chapter.getUpdatedAt()));
        out.put("rev", chapter.getRev());
        return out;
    }

    static Map<String, Object> lessonView(Lesson lesson) {
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("id", lesson.getId());
        out.put("chapterId", lesson.getChapterId());
        out.put("courseId", lesson.getCourseId());
        out.put("title", lesson.getTitle());
        out.put("kind", lesson.getKind());
        out.put("sortIndex", lesson.getSortIndex());
        out.put("durationMinutes", lesson.getDurationMinutes());
        out.put("required", lesson.getRequired());
        out.put("updatedAt", rfc3339(lesson.getUpdatedAt()));
        out.put("rev", lesson.getRev());
        return out;
    }

    static Map<String, Object> resourceView(LessonResource resource) {
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("id", resource.getId());
        out.put("lessonId", resource.getLessonId());
        out.put("resourceDomain", resource.getResourceDomain());
        out.put("resourceRef", resource.getResourceRef());
        out.put("resourceRole", resource.getResourceRole());
        out.put("sortIndex", resource.getSortIndex());
        out.put("note", resource.getNote());
        out.put("updatedAt", rfc3339(resource.getUpdatedAt()));
        out.put("rev", resource.getRev());
        return out;
    }

    static Map<String, Object> enrollmentView(Enrollment enrollment) {
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("id", enrollment.getId());
        out.put("courseId", enrollment.getCourseId());
        out.put("userId", enrollment.getUserId());
        out.put("status", enrollment.getStatus());
        out.put("enrolledAt", rfc3339(enrollment.getEnrolledAt()));
        out.put("completedAt", rfc3339(enrollment.getCompletedAt()));
        out.put("updatedAt", rfc3339(enrollment.getUpdatedAt()));
        out.put("rev", enrollment.getRev());
        return out;
    }

    static Map<String, Object> progressView(LessonProgress progress) {
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("id", progress.getId());
        out.put("enrollmentId", progress.getEnrollmentId());
        out.put("lessonId", progress.getLessonId());
        out.put("status", progress.getStatus());
        out.put("progressPercent", progress.getProgressPercent());
        out.put("positionStr", progress.getPositionStr());
        out.put("startedAt", rfc3339(progress.getStartedAt()));
        out.put("completedAt", rfc3339(progress.getCompletedAt()));
        out.put("updatedAt", rfc3339(progress.getUpdatedAt()));
        out.put("rev", progress.getRev());
        return out;
    }
}

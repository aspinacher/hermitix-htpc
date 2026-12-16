package com.bb_docs.hermitix.learn;

import com.bb_docs.hermitix.learn.mapper.ChapterMapper;
import com.bb_docs.hermitix.learn.mapper.CourseMapper;
import com.bb_docs.hermitix.learn.mapper.CourseMemberMapper;
import com.bb_docs.hermitix.learn.mapper.LessonMapper;
import com.bb_docs.hermitix.learn.mapper.LessonResourceMapper;
import com.bb_docs.hermitix.learn.model.Chapter;
import com.bb_docs.hermitix.learn.model.Course;
import com.bb_docs.hermitix.learn.model.CourseMember;
import com.bb_docs.hermitix.learn.model.Lesson;
import com.bb_docs.hermitix.learn.model.LessonResource;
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
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.UUID;

/** G6 LMS · B2 课程结构组端点（分册1 §3.2 课程结构组 13 路径族；路由全集=卷4 L5.1）：
 * 课程 CRUD + publish（422 missing[]）/archive（停新报名）+ 章节/课时/课时资源 CRUD。
 *
 * <p>纪律（B2 任务书）：信封 json() 只写 data（fe-fm 教训）；G16 归属——非属主/不存在一律 404 不泄露；
 * PUT rev 乐观锁 409（G10；结构实体 rev 必填）；分页 limit/offset（music/book 新约定）；camelCase 请求响应；
 * 时间 RFC3339 带时区（G12）。软删（deleted_at）策略在端点层（B1 mapper 为通用 CRUD）。</p>
 *
 * <p>路由顺序纪律：新路径全部位于 /api/learn/{courses,chapters,lessons,resources}/**，与既有
 * /api/learn/decks|cards|review|share|stats 路由族零交叠（first-match-wins 无碰撞；回归=LearnRouteOrderTest）。</p>
 */
final class LmsCourseEndpoints {

    private LmsCourseEndpoints() {
    }

    static void register(Router router, LearnEndpoints.Ctx c) {
        Middleware guard = LearnGuard.guard(c.auth());
        // 课程 CRUD + 状态迁移（publish/archive）
        router.get("/api/learn/courses", guard, e -> listCourses(e, c));
        router.post("/api/learn/courses", guard, e -> createCourse(e, c));
        router.get("/api/learn/courses/{id}", guard, e -> getCourse(e, c));
        router.put("/api/learn/courses/{id}", guard, e -> updateCourse(e, c));
        router.delete("/api/learn/courses/{id}", guard, e -> deleteCourse(e, c));
        router.post("/api/learn/courses/{id}/publish", guard, e -> publishCourse(e, c));
        router.post("/api/learn/courses/{id}/archive", guard, e -> archiveCourse(e, c));
        // 章节（一层嵌套；course_id+sort_index 定序）
        router.get("/api/learn/courses/{id}/chapters", guard, e -> listChapters(e, c));
        router.post("/api/learn/courses/{id}/chapters", guard, e -> createChapter(e, c));
        router.put("/api/learn/chapters/{id}", guard, e -> updateChapter(e, c));
        router.delete("/api/learn/chapters/{id}", guard, e -> deleteChapter(e, c));
        // 课时（kind 七值；course_id 冗余免 JOIN）
        router.get("/api/learn/chapters/{id}/lessons", guard, e -> listLessons(e, c));
        router.post("/api/learn/chapters/{id}/lessons", guard, e -> createLesson(e, c));
        router.put("/api/learn/lessons/{id}", guard, e -> updateLesson(e, c));
        router.delete("/api/learn/lessons/{id}", guard, e -> deleteLesson(e, c));
        // 课时资源（六域 ID 级引用；不变式①：解引用不删源）
        router.get("/api/learn/lessons/{id}/resources", guard, e -> listResources(e, c));
        router.post("/api/learn/lessons/{id}/resources", guard, e -> createResource(e, c));
        router.delete("/api/learn/resources/{id}", guard, e -> deleteResource(e, c));
    }

    // ---------- 课程列表/创建 ----------

    /** 可见范围（卷4 L5.1）=owner ∪ member；q/status/category/tag/difficulty 过滤（AND 并存）+ limit/offset 分页。
     *  课程卡口径（LRN-01）：totalLessons/completedLessons/progressPercent（完成%=已完成/总课时，请求者本人报名视角）；
     *  分类+标签组合筛选为 LRN-01 验收硬指标（category/tag 参，标签=任一命中；内存过滤与 q/status 同模式）。 */
    private static void listCourses(HttpExchange e, LearnEndpoints.Ctx c) {
        String userId = LearnGuard.userIdOf(e, c.auth());
        LmsSupport.Page page = LmsSupport.parsePage(e);
        Map<String, String> q = e.request().queryParams();
        String keyword = q.get("q");
        String status = q.get("status");
        if (status != null && !status.isBlank() && !LmsSupport.COURSE_STATUS.contains(status)) {
            throw new ApiException(ErrorCode.VALIDATION, "status 取值非法: " + status);
        }
        // LRN-01 分类/标签/难度过滤参（可选，AND 叠加；difficulty 枚举校验同 status 口径 422）
        String category = q.get("category");
        String tag = q.get("tag");
        String difficulty = q.get("difficulty");
        if (difficulty != null && !difficulty.isBlank() && !LmsSupport.DIFFICULTY.contains(difficulty)) {
            throw new ApiException(ErrorCode.VALIDATION, "difficulty 取值非法: " + difficulty);
        }
        List<Course> candidates = new ArrayList<>(c.data().mapper(CourseMapper.class).listByOwner(userId));
        for (CourseMember member : c.data().mapper(CourseMemberMapper.class).listByUserId(userId)) {
            // 成员=可见性层（分册1 §3.3）：仅 active 成员行计入（removed/invited 不可见）
            if (!LmsSupport.alive(member) || !"active".equals(member.getStatus())) {
                continue;
            }
            Course memberCourse = c.data().mapper(CourseMapper.class).findById(member.getCourseId());
            if (memberCourse != null && LmsSupport.alive(memberCourse)
                    && candidates.stream().noneMatch(x -> x.getId().equals(memberCourse.getId()))) {
                candidates.add(memberCourse);
            }
        }
        List<Course> filtered = candidates.stream()
                .filter(LmsSupport::alive)
                .filter(x -> status == null || status.isBlank() || status.equals(x.getStatus()))
                .filter(x -> keyword == null || keyword.isBlank() || LmsSupport.matchesKeyword(x, keyword))
                .filter(x -> category == null || category.isBlank() || LmsSupport.matchesCategory(x, category))
                .filter(x -> tag == null || tag.isBlank() || LmsSupport.matchesTag(x, tag))
                .filter(x -> difficulty == null || difficulty.isBlank() || difficulty.equals(x.getDifficulty()))
                .toList();
        // LRN-20 课程适龄过滤（服务端单源，分册1 §2 案 A/§4）：kid（在管儿童 ∧ 治理生效 ∧ cap 非 null）
        // 越级课程（ageRating>cap）不出现在 items；其余口径（admin/守护人/普通用户/无策略/不限）全量。
        // 未分级 fail-open 可见；kid 自有课程同口径不豁免（口径决策登记索引 §6）；静默过滤不泄露治理存在性。
        Integer kidCap = LmsSupport.kidCourseCap(c, userId);
        if (kidCap != null) {
            Map<String, Integer> learnRatings = LmsSupport.kidLearnRatings(c);
            filtered = filtered.stream()
                    .filter(x -> LmsSupport.kidCourseVisible(kidCap, learnRatings, x.getId()))
                    .toList();
        }
        List<Map<String, Object>> items = new ArrayList<>();
        for (Course course : filtered) {
            Map<String, Object> item = new LinkedHashMap<>(LmsSupport.courseView(course));
            List<Lesson> lessons = aliveLessons(c.data().mapper(LessonMapper.class).listByCourseId(course.getId()));
            int total = lessons.size();
            // LRN-10 L2：课时口径抽取共享 helper（LmsSupport.completedLessonCount）——课程列表与督导端点同函数调用=构造性差 0
            int completed = LmsSupport.completedLessonCount(c, course.getId(), userId, lessons);
            item.put("totalLessons", total);
            item.put("completedLessons", completed);
            item.put("progressPercent", total == 0 ? 0 : (int) Math.round(completed * 100.0 / total));
            items.add(item);
        }
        e.response().json(200, LmsSupport.pageOf(items, page));
    }

    /** 创建（≤5 字段+标题；LRN-02/LRN-01：title/category/difficulty/简介/封面；另收 subject/gradeLevel/tags 可选）：
     *  status 一律 draft，发布走 publish 端点。 */
    private static void createCourse(HttpExchange e, LearnEndpoints.Ctx c) {
        String userId = LearnGuard.userIdOf(e, c.auth());
        JsonNode body = LearnHttpSupport.jsonBody(e);
        String title = body.path("title").asText(null);
        LearnHttpSupport.requireNonBlank(title, "title");
        String visibility = LmsSupport.requireEnum(body, "visibility", LmsSupport.VISIBILITY);
        Integer estimatedMinutes = LmsSupport.optionalNonNegativeInt(body, "estimatedMinutes");
        Course course = new Course();
        course.setId(UUID.randomUUID().toString());
        course.setOwnerUserId(userId);
        course.setTitle(title.trim());
        course.setSubtitle(LmsSupport.optionalText(body, "subtitle"));
        course.setDescription(LmsSupport.optionalText(body, "description"));
        course.setCoverKey(LmsSupport.optionalText(body, "coverKey"));
        course.setSubject(LmsSupport.optionalText(body, "subject"));
        course.setGradeLevel(LmsSupport.optionalText(body, "gradeLevel"));
        // LRN-01 分类/标签/难度（V6）：分类自由短文本；标签 JSON 数组（写前归一去重）；难度三值枚举 422
        course.setCategory(LmsSupport.optionalCategory(body, "category"));
        course.setTags(LmsSupport.serializeTags(LmsSupport.optionalTagList(body, "tags")));
        course.setDifficulty(LmsSupport.optionalEnum(body, "difficulty", LmsSupport.DIFFICULTY, null));
        course.setStatus("draft");
        course.setVisibility(visibility);
        course.setEstimatedMinutes(estimatedMinutes);
        LocalDateTime now = LocalDateTime.now();
        course.setPublishedAt(null);
        course.setCreatedAt(now);
        course.setUpdatedAt(now);
        course.setRev(0);
        course.setDeletedAt(null);
        c.data().mapper(CourseMapper.class).insert(course);
        e.response().json(200, LmsSupport.courseView(course));
    }

    // ---------- 课程详情/更新/删除 ----------

    /** 详情（LRN-01/03）：课程视图 + 大纲树（章节嵌套课时；资源经 /lessons/{id}/resources 单独取）。
     *  可见性：owner 全权；非属主按 §3.3（family 开放 / shared 成员 / private 404）。 */
    private static void getCourse(HttpExchange e, LearnEndpoints.Ctx c) {
        String userId = LearnGuard.userIdOf(e, c.auth());
        String id = e.request().pathVar("id");
        LearnHttpSupport.requireNonBlank(id, "course id");
        Course course = LmsSupport.requireVisibleCourse(c, userId, id);
        // LRN-20 详情门禁（分册1 §4）：kid 越级课程 → 404 与不存在同形（G16 不泄露存在性）；
        // 与列表过滤同一判定 helper（构造性同源）；深链/直连 API 天然覆盖
        Integer kidCap = LmsSupport.kidCourseCap(c, userId);
        if (kidCap != null && !LmsSupport.kidCourseVisible(kidCap, LmsSupport.kidLearnRatings(c), course.getId())) {
            throw new ApiException(ErrorCode.NOT_FOUND, "课程不存在: " + id);
        }
        Map<String, Object> out = new LinkedHashMap<>(LmsSupport.courseView(course));
        List<Map<String, Object>> chapters = new ArrayList<>();
        for (Chapter chapter : aliveChapters(c.data().mapper(ChapterMapper.class).listByCourseId(course.getId()))) {
            Map<String, Object> chapterItem = new LinkedHashMap<>();
            chapterItem.put("id", chapter.getId());
            chapterItem.put("title", chapter.getTitle());
            chapterItem.put("sortIndex", chapter.getSortIndex());
            List<Map<String, Object>> lessons = new ArrayList<>();
            for (Lesson lesson : aliveLessons(c.data().mapper(LessonMapper.class).listByChapterId(chapter.getId()))) {
                lessons.add(LmsSupport.lessonView(lesson));
            }
            chapterItem.put("lessons", lessons);
            chapters.add(chapterItem);
        }
        out.put("chapters", chapters);
        e.response().json(200, out);
    }

    /** 部分更新（LRN-02）：rev 乐观锁必填（缺失 400/不一致 409）；status 不经本路由（走 publish/archive）。 */
    private static void updateCourse(HttpExchange e, LearnEndpoints.Ctx c) {
        String userId = LearnGuard.userIdOf(e, c.auth());
        String id = e.request().pathVar("id");
        LearnHttpSupport.requireNonBlank(id, "course id");
        Course course = LmsSupport.requireOwnedCourse(c, userId, id);
        JsonNode body = LearnHttpSupport.jsonBody(e);
        int newRev = LmsSupport.requireRev(body, course.getRev());
        if (body.has("status")) {
            throw new ApiException(ErrorCode.VALIDATION, "status 须经 publish/archive 端点变更");
        }
        if (body.has("title") && !body.get("title").isNull()) {
            String newTitle = body.get("title").isTextual() ? body.get("title").asText() : null;
            LearnHttpSupport.requireNonBlank(newTitle, "title");
            course.setTitle(newTitle.trim());
        }
        if (body.has("subtitle")) {
            course.setSubtitle(LmsSupport.optionalText(body, "subtitle"));
        }
        if (body.has("description")) {
            course.setDescription(LmsSupport.optionalText(body, "description"));
        }
        if (body.has("coverKey")) {
            course.setCoverKey(LmsSupport.optionalText(body, "coverKey"));
        }
        if (body.has("subject")) {
            course.setSubject(LmsSupport.optionalText(body, "subject"));
        }
        if (body.has("gradeLevel")) {
            course.setGradeLevel(LmsSupport.optionalText(body, "gradeLevel"));
        }
        // LRN-01 分类/标签/难度部分更新（V6）：显式 null/空白=清空语义（同 optionalText 口径）
        if (body.has("category")) {
            course.setCategory(LmsSupport.optionalCategory(body, "category"));
        }
        if (body.has("tags")) {
            course.setTags(LmsSupport.serializeTags(LmsSupport.optionalTagList(body, "tags")));
        }
        if (body.has("difficulty")) {
            course.setDifficulty(LmsSupport.optionalEnum(body, "difficulty", LmsSupport.DIFFICULTY, null));
        }
        if (body.has("visibility")) {
            course.setVisibility(LmsSupport.requireEnum(body, "visibility", LmsSupport.VISIBILITY));
        }
        if (body.has("estimatedMinutes")) {
            course.setEstimatedMinutes(LmsSupport.optionalNonNegativeInt(body, "estimatedMinutes"));
        }
        course.setRev(newRev);
        course.setUpdatedAt(LocalDateTime.now());
        c.data().mapper(CourseMapper.class).update(course);
        e.response().json(200, LmsSupport.courseView(course));
    }

    /** 软删（deleted_at，30 天可恢复口径；结构/报名/进度行保留待恢复）；非属主 404。 */
    private static void deleteCourse(HttpExchange e, LearnEndpoints.Ctx c) {
        String userId = LearnGuard.userIdOf(e, c.auth());
        String id = e.request().pathVar("id");
        LearnHttpSupport.requireNonBlank(id, "course id");
        Course course = LmsSupport.requireOwnedCourse(c, userId, id);
        LocalDateTime now = LocalDateTime.now();
        course.setDeletedAt(now);
        course.setRev(course.getRev() + 1);
        course.setUpdatedAt(now);
        c.data().mapper(CourseMapper.class).update(course);
        e.response().noContent();
    }

    // ---------- publish / archive ----------

    /** 发布前置校验（LRN-18 口径）：章节/课时/资源引用三项，缺失项进 missing[] → 422。
     *  Envelope.error 无 data 通道，missing[] 走错误消息（machine-readable: missing=[...]）。 */
    private static void publishCourse(HttpExchange e, LearnEndpoints.Ctx c) {
        String userId = LearnGuard.userIdOf(e, c.auth());
        String id = e.request().pathVar("id");
        LearnHttpSupport.requireNonBlank(id, "course id");
        Course course = LmsSupport.requireOwnedCourse(c, userId, id);
        if ("published".equals(course.getStatus())) {
            throw new ApiException(ErrorCode.CONFLICT, "课程已发布");
        }
        if ("archived".equals(course.getStatus())) {
            throw new ApiException(ErrorCode.CONFLICT, "课程已归档，不可发布");
        }
        Set<String> missing = new LinkedHashSet<>();
        List<Chapter> chapters = aliveChapters(c.data().mapper(ChapterMapper.class).listByCourseId(id));
        if (chapters.isEmpty()) {
            missing.add("chapters");
        }
        List<Lesson> allLessons = new ArrayList<>();
        for (Chapter chapter : chapters) {
            List<Lesson> lessons = aliveLessons(c.data().mapper(LessonMapper.class).listByChapterId(chapter.getId()));
            if (lessons.isEmpty()) {
                missing.add("lessons");
            }
            allLessons.addAll(lessons);
        }
        for (Lesson lesson : allLessons) {
            if (!LmsSupport.RESOURCE_REQUIRED_KIND.contains(lesson.getKind())) {
                continue;
            }
            if (aliveResources(c.data().mapper(LessonResourceMapper.class).listByLessonId(lesson.getId())).isEmpty()) {
                missing.add("resources");
                break;
            }
        }
        if (!missing.isEmpty()) {
            throw new ApiException(ErrorCode.VALIDATION, "课程未达发布条件: missing=" + missing);
        }
        LocalDateTime now = LocalDateTime.now();
        course.setStatus("published");
        course.setPublishedAt(now);
        course.setRev(course.getRev() + 1);
        course.setUpdatedAt(now);
        c.data().mapper(CourseMapper.class).update(course);
        e.response().json(200, LmsSupport.courseView(course));
    }

    /** 归档=停止新报名（报名端点对 archived 409）；重复归档 409。 */
    private static void archiveCourse(HttpExchange e, LearnEndpoints.Ctx c) {
        String userId = LearnGuard.userIdOf(e, c.auth());
        String id = e.request().pathVar("id");
        LearnHttpSupport.requireNonBlank(id, "course id");
        Course course = LmsSupport.requireOwnedCourse(c, userId, id);
        if ("archived".equals(course.getStatus())) {
            throw new ApiException(ErrorCode.CONFLICT, "课程已归档");
        }
        LocalDateTime now = LocalDateTime.now();
        course.setStatus("archived");
        course.setRev(course.getRev() + 1);
        course.setUpdatedAt(now);
        c.data().mapper(CourseMapper.class).update(course);
        e.response().json(200, LmsSupport.courseView(course));
    }

    // ---------- 章节 ----------

    private static void listChapters(HttpExchange e, LearnEndpoints.Ctx c) {
        String userId = LearnGuard.userIdOf(e, c.auth());
        String id = e.request().pathVar("id");
        LearnHttpSupport.requireNonBlank(id, "course id");
        LmsSupport.requireVisibleCourse(c, userId, id);
        LmsSupport.Page page = LmsSupport.parsePage(e);
        List<Chapter> chapters = aliveChapters(c.data().mapper(ChapterMapper.class).listByCourseId(id));
        e.response().json(200, LmsSupport.pageOf(chapters.stream().map(LmsSupport::chapterView).toList(), page));
    }

    private static void createChapter(HttpExchange e, LearnEndpoints.Ctx c) {
        String userId = LearnGuard.userIdOf(e, c.auth());
        String id = e.request().pathVar("id");
        LearnHttpSupport.requireNonBlank(id, "course id");
        LmsSupport.requireOwnedCourse(c, userId, id);
        JsonNode body = LearnHttpSupport.jsonBody(e);
        String title = body.path("title").asText(null);
        LearnHttpSupport.requireNonBlank(title, "title");
        Integer sortIndex = LmsSupport.optionalNonNegativeInt(body, "sortIndex");
        if (sortIndex == null) {
            sortIndex = aliveChapters(c.data().mapper(ChapterMapper.class).listByCourseId(id)).stream()
                    .mapToInt(Chapter::getSortIndex).max().orElse(-1) + 1;
        }
        Chapter chapter = new Chapter();
        chapter.setId(UUID.randomUUID().toString());
        chapter.setCourseId(id);
        chapter.setTitle(title.trim());
        chapter.setSortIndex(sortIndex);
        chapter.setUpdatedAt(LocalDateTime.now());
        chapter.setRev(0);
        chapter.setDeletedAt(null);
        c.data().mapper(ChapterMapper.class).insert(chapter);
        e.response().json(200, LmsSupport.chapterView(chapter));
    }

    private static void updateChapter(HttpExchange e, LearnEndpoints.Ctx c) {
        String userId = LearnGuard.userIdOf(e, c.auth());
        String chapterId = e.request().pathVar("id");
        LearnHttpSupport.requireNonBlank(chapterId, "chapter id");
        Chapter chapter = requireOwnedChapter(c, userId, chapterId);
        JsonNode body = LearnHttpSupport.jsonBody(e);
        int newRev = LmsSupport.requireRev(body, chapter.getRev());
        if (body.has("title") && !body.get("title").isNull()) {
            String newTitle = body.get("title").isTextual() ? body.get("title").asText() : null;
            LearnHttpSupport.requireNonBlank(newTitle, "title");
            chapter.setTitle(newTitle.trim());
        }
        if (body.has("sortIndex")) {
            Integer sortIndex = LmsSupport.optionalNonNegativeInt(body, "sortIndex");
            if (sortIndex == null) {
                throw new ApiException(ErrorCode.BAD_REQUEST, "sortIndex 不得为空");
            }
            chapter.setSortIndex(sortIndex);
        }
        chapter.setRev(newRev);
        chapter.setUpdatedAt(LocalDateTime.now());
        c.data().mapper(ChapterMapper.class).update(chapter);
        e.response().json(200, LmsSupport.chapterView(chapter));
    }

    /** 删除：课时非空 → 409（须先清空/移课时；B2 不做级联删课时——LRN-03 移课时不丢进度）。 */
    private static void deleteChapter(HttpExchange e, LearnEndpoints.Ctx c) {
        String userId = LearnGuard.userIdOf(e, c.auth());
        String chapterId = e.request().pathVar("id");
        LearnHttpSupport.requireNonBlank(chapterId, "chapter id");
        Chapter chapter = requireOwnedChapter(c, userId, chapterId);
        if (!aliveLessons(c.data().mapper(LessonMapper.class).listByChapterId(chapterId)).isEmpty()) {
            throw new ApiException(ErrorCode.CONFLICT, "章节下存在课时，须先清空或移课时");
        }
        LocalDateTime now = LocalDateTime.now();
        chapter.setDeletedAt(now);
        chapter.setRev(chapter.getRev() + 1);
        chapter.setUpdatedAt(now);
        c.data().mapper(ChapterMapper.class).update(chapter);
        e.response().noContent();
    }

    // ---------- 课时 ----------

    private static void listLessons(HttpExchange e, LearnEndpoints.Ctx c) {
        String userId = LearnGuard.userIdOf(e, c.auth());
        String chapterId = e.request().pathVar("id");
        LearnHttpSupport.requireNonBlank(chapterId, "chapter id");
        Chapter chapter = requireChapter(c, chapterId);
        LmsSupport.requireVisibleCourse(c, userId, chapter.getCourseId());
        LmsSupport.Page page = LmsSupport.parsePage(e);
        List<Lesson> lessons = aliveLessons(c.data().mapper(LessonMapper.class).listByChapterId(chapterId));
        e.response().json(200, LmsSupport.pageOf(lessons.stream().map(LmsSupport::lessonView).toList(), page));
    }

    /** 创建：kind 七值必填（reading/video/audio/quiz/assignment/exam/external）；course_id 冗余自章节。 */
    private static void createLesson(HttpExchange e, LearnEndpoints.Ctx c) {
        String userId = LearnGuard.userIdOf(e, c.auth());
        String chapterId = e.request().pathVar("id");
        LearnHttpSupport.requireNonBlank(chapterId, "chapter id");
        Chapter chapter = requireChapter(c, chapterId);
        LmsSupport.requireOwnedCourse(c, userId, chapter.getCourseId());
        JsonNode body = LearnHttpSupport.jsonBody(e);
        String title = body.path("title").asText(null);
        LearnHttpSupport.requireNonBlank(title, "title");
        String kind = LmsSupport.requireEnum(body, "kind", LmsSupport.LESSON_KIND);
        Integer durationMinutes = LmsSupport.optionalNonNegativeInt(body, "durationMinutes");
        int required = LmsSupport.optionalRequired(body, 1);
        Integer sortIndex = LmsSupport.optionalNonNegativeInt(body, "sortIndex");
        if (sortIndex == null) {
            sortIndex = aliveLessons(c.data().mapper(LessonMapper.class).listByChapterId(chapterId)).stream()
                    .mapToInt(Lesson::getSortIndex).max().orElse(-1) + 1;
        }
        Lesson lesson = new Lesson();
        lesson.setId(UUID.randomUUID().toString());
        lesson.setChapterId(chapterId);
        lesson.setCourseId(chapter.getCourseId());
        lesson.setTitle(title.trim());
        lesson.setKind(kind);
        lesson.setSortIndex(sortIndex);
        lesson.setDurationMinutes(durationMinutes);
        lesson.setRequired(required);
        lesson.setUpdatedAt(LocalDateTime.now());
        lesson.setRev(0);
        lesson.setDeletedAt(null);
        c.data().mapper(LessonMapper.class).insert(lesson);
        e.response().json(200, LmsSupport.lessonView(lesson));
    }

    /** 部分更新：rev 必填；chapterId 迁移=同课程内移课时（冗余 course_id 跟随目标章节；进度按 lesson_id 不丢）。 */
    private static void updateLesson(HttpExchange e, LearnEndpoints.Ctx c) {
        String userId = LearnGuard.userIdOf(e, c.auth());
        String lessonId = e.request().pathVar("id");
        LearnHttpSupport.requireNonBlank(lessonId, "lesson id");
        Lesson lesson = requireOwnedLesson(c, userId, lessonId);
        JsonNode body = LearnHttpSupport.jsonBody(e);
        int newRev = LmsSupport.requireRev(body, lesson.getRev());
        if (body.has("title") && !body.get("title").isNull()) {
            String newTitle = body.get("title").isTextual() ? body.get("title").asText() : null;
            LearnHttpSupport.requireNonBlank(newTitle, "title");
            lesson.setTitle(newTitle.trim());
        }
        if (body.has("kind")) {
            lesson.setKind(LmsSupport.requireEnum(body, "kind", LmsSupport.LESSON_KIND));
        }
        if (body.has("sortIndex")) {
            Integer sortIndex = LmsSupport.optionalNonNegativeInt(body, "sortIndex");
            if (sortIndex == null) {
                throw new ApiException(ErrorCode.BAD_REQUEST, "sortIndex 不得为空");
            }
            lesson.setSortIndex(sortIndex);
        }
        if (body.has("durationMinutes")) {
            lesson.setDurationMinutes(LmsSupport.optionalNonNegativeInt(body, "durationMinutes"));
        }
        if (body.has("required")) {
            lesson.setRequired(LmsSupport.optionalRequired(body, lesson.getRequired() == null ? 1 : lesson.getRequired()));
        }
        if (body.has("chapterId")) {
            String target = body.get("chapterId").isTextual() ? body.get("chapterId").asText() : null;
            LearnHttpSupport.requireNonBlank(target, "chapterId");
            Chapter targetChapter = requireChapter(c, target);
            LmsSupport.requireOwnedCourse(c, userId, targetChapter.getCourseId());
            lesson.setChapterId(target);
            lesson.setCourseId(targetChapter.getCourseId());
        }
        lesson.setRev(newRev);
        lesson.setUpdatedAt(LocalDateTime.now());
        c.data().mapper(LessonMapper.class).update(lesson);
        e.response().json(200, LmsSupport.lessonView(lesson));
    }

    /** 删除课时：软删 + 级联软删其资源引用行（解引用语义；源域内容不动；进度行保留）。 */
    private static void deleteLesson(HttpExchange e, LearnEndpoints.Ctx c) {
        String userId = LearnGuard.userIdOf(e, c.auth());
        String lessonId = e.request().pathVar("id");
        LearnHttpSupport.requireNonBlank(lessonId, "lesson id");
        Lesson lesson = requireOwnedLesson(c, userId, lessonId);
        LocalDateTime now = LocalDateTime.now();
        lesson.setDeletedAt(now);
        lesson.setRev(lesson.getRev() + 1);
        lesson.setUpdatedAt(now);
        c.data().mapper(LessonMapper.class).update(lesson);
        for (LessonResource resource : aliveResources(c.data().mapper(LessonResourceMapper.class).listByLessonId(lessonId))) {
            resource.setDeletedAt(now);
            resource.setRev(resource.getRev() + 1);
            resource.setUpdatedAt(now);
            c.data().mapper(LessonResourceMapper.class).update(resource);
        }
        e.response().noContent();
    }

    // ---------- 课时资源（六域 ID 级引用） ----------

    private static void listResources(HttpExchange e, LearnEndpoints.Ctx c) {
        String userId = LearnGuard.userIdOf(e, c.auth());
        String lessonId = e.request().pathVar("id");
        LearnHttpSupport.requireNonBlank(lessonId, "lesson id");
        Lesson lesson = requireLesson(c, lessonId);
        LmsSupport.requireVisibleCourse(c, userId, lesson.getCourseId());
        LmsSupport.Page page = LmsSupport.parsePage(e);
        List<LessonResource> resources = aliveResources(c.data().mapper(LessonResourceMapper.class).listByLessonId(lessonId));
        e.response().json(200, LmsSupport.pageOf(resources.stream().map(LmsSupport::resourceView).toList(), page));
    }

    /** 创建资源引用：resource_domain 七值 + resource_ref 非空 + resource_role 三值（默认 primary）。
     *  不变式①：只存 ID 级定位器，不复制内容（卷1 §L1.3）。 */
    private static void createResource(HttpExchange e, LearnEndpoints.Ctx c) {
        String userId = LearnGuard.userIdOf(e, c.auth());
        String lessonId = e.request().pathVar("id");
        LearnHttpSupport.requireNonBlank(lessonId, "lesson id");
        Lesson lesson = requireLesson(c, lessonId);
        LmsSupport.requireOwnedCourse(c, userId, lesson.getCourseId());
        JsonNode body = LearnHttpSupport.jsonBody(e);
        String domain = LmsSupport.requireEnum(body, "resourceDomain", LmsSupport.RESOURCE_DOMAIN);
        String ref = body.path("resourceRef").asText(null);
        LearnHttpSupport.requireNonBlank(ref, "resourceRef");
        String role = LmsSupport.optionalEnum(body, "resourceRole", LmsSupport.RESOURCE_ROLE, "primary");
        Integer sortIndex = LmsSupport.optionalNonNegativeInt(body, "sortIndex");
        if (sortIndex == null) {
            sortIndex = aliveResources(c.data().mapper(LessonResourceMapper.class).listByLessonId(lessonId)).stream()
                    .mapToInt(LessonResource::getSortIndex).max().orElse(-1) + 1;
        }
        LessonResource resource = new LessonResource();
        resource.setId(UUID.randomUUID().toString());
        resource.setLessonId(lessonId);
        resource.setResourceDomain(domain);
        resource.setResourceRef(ref.trim());
        resource.setResourceRole(role);
        resource.setSortIndex(sortIndex);
        resource.setNote(LmsSupport.optionalText(body, "note"));
        resource.setUpdatedAt(LocalDateTime.now());
        resource.setRev(0);
        resource.setDeletedAt(null);
        c.data().mapper(LessonResourceMapper.class).insert(resource);
        e.response().json(200, LmsSupport.resourceView(resource));
    }

    /** 删除资源引用：解引用不删源（L1.3 不变式①）——仅软删引用行，源域内容不受影响。 */
    private static void deleteResource(HttpExchange e, LearnEndpoints.Ctx c) {
        String userId = LearnGuard.userIdOf(e, c.auth());
        String resourceId = e.request().pathVar("id");
        LearnHttpSupport.requireNonBlank(resourceId, "resource id");
        LessonResource resource = c.data().mapper(LessonResourceMapper.class).findById(resourceId);
        if (resource == null || resource.getDeletedAt() != null) {
            throw new ApiException(ErrorCode.NOT_FOUND, "资源引用不存在: " + resourceId);
        }
        Lesson lesson = requireLesson(c, resource.getLessonId());
        LmsSupport.requireOwnedCourse(c, userId, lesson.getCourseId());
        LocalDateTime now = LocalDateTime.now();
        resource.setDeletedAt(now);
        resource.setRev(resource.getRev() + 1);
        resource.setUpdatedAt(now);
        c.data().mapper(LessonResourceMapper.class).update(resource);
        e.response().noContent();
    }

    // ---------- 归属校验（G16：非属主/不存在一律 404，消息同形不泄露存在性） ----------

    private static Chapter requireChapter(LearnEndpoints.Ctx c, String chapterId) {
        Chapter chapter = c.data().mapper(ChapterMapper.class).findById(chapterId);
        if (chapter == null || chapter.getDeletedAt() != null) {
            throw new ApiException(ErrorCode.NOT_FOUND, "章节不存在: " + chapterId);
        }
        return chapter;
    }

    private static Chapter requireOwnedChapter(LearnEndpoints.Ctx c, String userId, String chapterId) {
        Chapter chapter = requireChapter(c, chapterId);
        LmsSupport.requireOwnedCourse(c, userId, chapter.getCourseId());
        return chapter;
    }

    private static Lesson requireLesson(LearnEndpoints.Ctx c, String lessonId) {
        Lesson lesson = c.data().mapper(LessonMapper.class).findById(lessonId);
        if (lesson == null || lesson.getDeletedAt() != null) {
            throw new ApiException(ErrorCode.NOT_FOUND, "课时不存在: " + lessonId);
        }
        return lesson;
    }

    private static Lesson requireOwnedLesson(LearnEndpoints.Ctx c, String userId, String lessonId) {
        Lesson lesson = requireLesson(c, lessonId);
        LmsSupport.requireOwnedCourse(c, userId, lesson.getCourseId());
        return lesson;
    }

    // ---------- 软删过滤 ----------

    private static List<Chapter> aliveChapters(List<Chapter> rows) {
        return rows.stream().filter(LmsSupport::alive).toList();
    }

    private static List<Lesson> aliveLessons(List<Lesson> rows) {
        return rows.stream().filter(LmsSupport::alive).toList();
    }

    private static List<LessonResource> aliveResources(List<LessonResource> rows) {
        return rows.stream().filter(LmsSupport::alive).toList();
    }
}

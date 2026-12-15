package com.bb_docs.hermitix.learn;

import com.bb_docs.hermitix.learn.mapper.CourseMapper;
import com.bb_docs.hermitix.learn.mapper.CourseMemberMapper;
import com.bb_docs.hermitix.learn.mapper.LessonResourceMapper;
import com.bb_docs.hermitix.learn.mapper.LearnMappers;
import com.bb_docs.hermitix.learn.mapper.LmsMappers;
import com.bb_docs.hermitix.learn.model.Course;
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
import java.util.regex.Pattern;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

/** G6 LMS · B2 课程结构组端点 H2 实证（分册1 §6 B2 口径）：路由+信封 data 口径（fe-fm 教训）+
 * 归属 404（G16）+rev 409+publish 422 missing[]+枚举 422+软删+路由注册完整性。
 * 夹具=LearnH2DataAccess（真实 Flyway+MODE=MySQL+生产 mapper XML），惯例同 LearnDeckShareTest。 */
class LearnLmsCourseEndpointsTest {

    private static final String U1 = "u1";
    private static final String U2 = "u2";
    private static final String U3 = "u3";
    private static final Pattern RFC3339 = Pattern.compile("\\d{4}-\\d{2}-\\d{2}T\\d{2}:\\d{2}:\\d{2}(\\.\\d+)?[+-]\\d{2}:\\d{2}");

    private LearnH2DataAccess data;
    private LearnTestRouter router;

    @BeforeEach
    void setUp() {
        data = LearnH2DataAccess.start();
        data.migrate(List.of(LearnH2DataAccess.MIGRATION_LOCATION), LearnH2DataAccess.HISTORY_TABLE);
        data.registerMappers(LearnMappers.all());
        data.registerMappers(LmsMappers.all());
        router = new LearnTestRouter();
        LearnEndpoints.Ctx ctx = new LearnEndpoints.Ctx(data, new LearnTestAuthService(), null);
        // 生产注册顺序（LearnPlugin.start 一致）
        LearnDeckShareEndpoints.register(router, ctx);
        LearnDeckTransferEndpoints.register(router, ctx);
        LmsCourseEndpoints.register(router, ctx);
        LmsEnrollmentEndpoints.register(router, ctx);
        LearnEndpoints.register(router, ctx);
    }

    @AfterEach
    void tearDown() {
        if (data != null) {
            data.close();
        }
    }

    // ---------- 创建/信封/时间 ----------

    @Test
    @DisplayName("创建课程：信封 data 口径（body=数据对象本身）+camelCase+RFC3339 带时区（G12）+详情大纲")
    @SuppressWarnings("unchecked")
    void courseCreateEnvelopeAndTimes() throws Exception {
        HttpExchange created = call("POST", "/api/learn/courses", null, Map.of(),
                "{\"title\":\"数学思维\",\"visibility\":\"family\",\"subject\":\"数学\",\"estimatedMinutes\":120,\"gradeLevel\":\"G3\"}", U1);
        assertEquals(200, ((LearnTestExchange.CapturedResponse) created.response()).status());
        Map<String, Object> body = (Map<String, Object>) ((LearnTestExchange.CapturedResponse) created.response()).body();
        assertEquals(U1, body.get("ownerUserId"));
        assertEquals("数学思维", body.get("title"));
        assertEquals("family", body.get("visibility"));
        assertEquals("draft", body.get("status"));
        assertEquals(0, body.get("rev"));
        assertEquals(120, body.get("estimatedMinutes"));
        assertNotNull(body.get("createdAt"));
        assertTrue(RFC3339.matcher((String) body.get("createdAt")).matches(),
                "createdAt 必须 RFC3339 带时区: " + body.get("createdAt"));
        assertTrue(RFC3339.matcher((String) body.get("updatedAt")).matches());

        HttpExchange detail = call("GET", "/api/learn/courses/{id}", null, Map.of("id", (String) body.get("id")), null, U1);
        Map<String, Object> detailBody = (Map<String, Object>) ((LearnTestExchange.CapturedResponse) detail.response()).body();
        assertEquals(body.get("id"), detailBody.get("id"));
        assertEquals(List.of(), detailBody.get("chapters"), "新课程大纲为空");
    }

    @Test
    @DisplayName("创建校验：title 缺失 400；visibility 缺失 400/非法 422；estimatedMinutes 负值 422")
    void courseCreateValidation() throws Exception {
        expectFailure(ErrorCode.BAD_REQUEST, "POST", "/api/learn/courses", null, Map.of(),
                "{\"visibility\":\"family\"}", U1);
        expectFailure(ErrorCode.BAD_REQUEST, "POST", "/api/learn/courses", null, Map.of(),
                "{\"title\":\"x\"}", U1);
        expectFailure(ErrorCode.VALIDATION, "POST", "/api/learn/courses", null, Map.of(),
                "{\"title\":\"x\",\"visibility\":\"public\"}", U1);
        expectFailure(ErrorCode.VALIDATION, "POST", "/api/learn/courses", null, Map.of(),
                "{\"title\":\"x\",\"visibility\":\"family\",\"estimatedMinutes\":-5}", U1);
    }

    // ---------- 列表/可见范围 ----------

    @Test
    @DisplayName("列表：owner ∪ member 口径+q/status 过滤+limit/offset 分页；非成员非 owner 列表为空")
    @SuppressWarnings("unchecked")
    void courseListOwnerScopeAndFilters() throws Exception {
        String c1 = createCourse(U1, "英语课", "family");
        createCourse(U1, "日语课", "private");

        HttpExchange list = call("GET", "/api/learn/courses", null, Map.of(), null, U1);
        Map<String, Object> body = (Map<String, Object>) ((LearnTestExchange.CapturedResponse) list.response()).body();
        assertEquals(Set.of("items", "limit", "offset"), body.keySet(), "分页信封键集（fe-fm：数据在 data 下）");
        assertEquals(50, body.get("limit"));
        assertEquals(0, body.get("offset"));
        assertEquals(2, ((List<Object>) body.get("items")).size());
        Map<String, Object> item = (Map<String, Object>) ((List<Object>) body.get("items")).get(0);
        assertTrue(item.containsKey("totalLessons"), "课程卡口径：totalLessons");
        assertTrue(item.containsKey("progressPercent"), "课程卡口径：progressPercent");

        HttpExchange filtered = call("GET", "/api/learn/courses", "q=英语", Map.of(), null, U1);
        assertEquals(1, ((List<Object>) ((Map<String, Object>) ((LearnTestExchange.CapturedResponse) filtered.response()).body()).get("items")).size());
        HttpExchange byStatus = call("GET", "/api/learn/courses", "status=published", Map.of(), null, U1);
        assertEquals(0, ((List<Object>) ((Map<String, Object>) ((LearnTestExchange.CapturedResponse) byStatus.response()).body()).get("items")).size(),
                "draft 课程不得命中 status=published");
        HttpExchange paged = call("GET", "/api/learn/courses", "limit=1", Map.of(), null, U1);
        Map<String, Object> pagedBody = (Map<String, Object>) ((LearnTestExchange.CapturedResponse) paged.response()).body();
        assertEquals(1, pagedBody.get("limit"));
        assertEquals(1, ((List<Object>) pagedBody.get("items")).size());

        HttpExchange other = call("GET", "/api/learn/courses", null, Map.of(), null, U2);
        assertTrue(((List<Object>) ((Map<String, Object>) ((LearnTestExchange.CapturedResponse) other.response()).body()).get("items")).isEmpty(),
                "U2 无自有/成员课程 → 列表为空（B1 无 list-all mapper，family 无成员课程不可枚举=披露项）");
        // c1 虽为 family，U2 仍可按 ID 读详情（§3.3 family 开放）——列表枚举与 ID 访问口径差异见批次回报
        HttpExchange u2Detail = call("GET", "/api/learn/courses/{id}", null, Map.of("id", c1), null, U2);
        assertEquals(200, ((LearnTestExchange.CapturedResponse) u2Detail.response()).status());
    }

    // ---------- rev 乐观锁 ----------

    @Test
    @DisplayName("PUT 课程：rev 乐观锁——缺失 400/不一致 409/命中 rev+1；status 直改 422；非属主 404")
    @SuppressWarnings("unchecked")
    void courseUpdateRevLock() throws Exception {
        String courseId = createCourse(U1, "原标题", "family");
        HttpExchange ok = call("PUT", "/api/learn/courses/{id}", null, Map.of("id", courseId),
                "{\"title\":\"新标题\",\"rev\":0}", U1);
        assertEquals(200, ((LearnTestExchange.CapturedResponse) ok.response()).status());
        Map<String, Object> body = (Map<String, Object>) ((LearnTestExchange.CapturedResponse) ok.response()).body();
        assertEquals("新标题", body.get("title"));
        assertEquals(1, body.get("rev"));

        expectFailure(ErrorCode.CONFLICT, "PUT", "/api/learn/courses/{id}", null, Map.of("id", courseId),
                "{\"title\":\"再改\",\"rev\":0}", U1);
        expectFailure(ErrorCode.BAD_REQUEST, "PUT", "/api/learn/courses/{id}", null, Map.of("id", courseId),
                "{\"title\":\"再改\"}", U1);
        expectFailure(ErrorCode.VALIDATION, "PUT", "/api/learn/courses/{id}", null, Map.of("id", courseId),
                "{\"rev\":1,\"status\":\"published\"}", U1);
        // 非属主（family 可读不可写）→ 404
        expectFailure(ErrorCode.NOT_FOUND, "PUT", "/api/learn/courses/{id}", null, Map.of("id", courseId),
                "{\"title\":\"越权\",\"rev\":1}", U2);
    }

    // ---------- 软删 ----------

    @Test
    @DisplayName("DELETE 课程=软删（deleted_at）：详情/列表即隐；行保留（30 天可恢复口径）")
    void courseDeleteSoft() throws Exception {
        String courseId = createCourse(U1, "待删课", "private");
        HttpExchange deleted = call("DELETE", "/api/learn/courses/{id}", null, Map.of("id", courseId), null, U1);
        assertTrue(((LearnTestExchange.CapturedResponse) deleted.response()).isNoContent());
        expectFailure(ErrorCode.NOT_FOUND, "GET", "/api/learn/courses/{id}", null, Map.of("id", courseId), null, U1);
        HttpExchange list = call("GET", "/api/learn/courses", null, Map.of(), null, U1);
        assertEquals(0, ((List<Object>) ((Map<String, Object>) ((LearnTestExchange.CapturedResponse) list.response()).body()).get("items")).size());
        Course row = data.mapper(CourseMapper.class).findById(courseId);
        assertNotNull(row, "软删行必须保留（可恢复）");
        assertNotNull(row.getDeletedAt());
    }

    // ---------- publish 校验 ----------

    @Test
    @DisplayName("publish：missing[] 三段校验（chapters/lessons/resources）→ 422；补齐后 200；重复 409")
    @SuppressWarnings("unchecked")
    void publishMissingValidation() throws Exception {
        String courseId = createCourse(U1, "发布课", "family");
        ApiException noChapter = expectFailure(ErrorCode.VALIDATION, "POST", "/api/learn/courses/{id}/publish", null,
                Map.of("id", courseId), null, U1);
        assertTrue(noChapter.getMessage().contains("chapters"), "missing 必须含 chapters: " + noChapter.getMessage());

        String chapterId = createChapter(courseId, U1, "第一章");
        ApiException noLesson = expectFailure(ErrorCode.VALIDATION, "POST", "/api/learn/courses/{id}/publish", null,
                Map.of("id", courseId), null, U1);
        assertTrue(noLesson.getMessage().contains("lessons"), "missing 必须含 lessons: " + noLesson.getMessage());

        createLesson(chapterId, U1, "视频课", "video");
        ApiException noResource = expectFailure(ErrorCode.VALIDATION, "POST", "/api/learn/courses/{id}/publish", null,
                Map.of("id", courseId), null, U1);
        assertTrue(noResource.getMessage().contains("resources"), "missing 必须含 resources: " + noResource.getMessage());

        String lessonId = listLessonsOf(courseId, U1).get(0);
        createResource(lessonId, U1, "media", "media:item-1");
        HttpExchange published = call("POST", "/api/learn/courses/{id}/publish", null, Map.of("id", courseId), null, U1);
        assertEquals(200, ((LearnTestExchange.CapturedResponse) published.response()).status());
        Map<String, Object> body = (Map<String, Object>) ((LearnTestExchange.CapturedResponse) published.response()).body();
        assertEquals("published", body.get("status"));
        assertNotNull(body.get("publishedAt"));
        assertTrue(RFC3339.matcher((String) body.get("publishedAt")).matches());

        expectFailure(ErrorCode.CONFLICT, "POST", "/api/learn/courses/{id}/publish", null,
                Map.of("id", courseId), null, U1);
    }

    @Test
    @DisplayName("archive：draft→archived 200；重复归档 409；归档后不可发布 409、停止新报名 409")
    @SuppressWarnings("unchecked")
    void archiveTransition() throws Exception {
        String courseId = createCourse(U1, "归档课", "family");
        HttpExchange archived = call("POST", "/api/learn/courses/{id}/archive", null, Map.of("id", courseId), null, U1);
        assertEquals(200, ((LearnTestExchange.CapturedResponse) archived.response()).status());
        assertEquals("archived", ((Map<String, Object>) ((LearnTestExchange.CapturedResponse) archived.response()).body()).get("status"));
        expectFailure(ErrorCode.CONFLICT, "POST", "/api/learn/courses/{id}/archive", null,
                Map.of("id", courseId), null, U1);
        expectFailure(ErrorCode.CONFLICT, "POST", "/api/learn/courses/{id}/publish", null,
                Map.of("id", courseId), null, U1);
        expectFailure(ErrorCode.CONFLICT, "POST", "/api/learn/courses/{id}/enroll", null,
                Map.of("id", courseId), null, U1);
    }

    // ---------- 章节 ----------

    @Test
    @DisplayName("章节 CRUD：自动 sortIndex+列表排序+PUT rev 锁+有课时 DELETE 409+非属主 404")
    @SuppressWarnings("unchecked")
    void chapterCrud() throws Exception {
        String courseId = createCourse(U1, "章节课", "family");
        String ch1 = createChapter(courseId, U1, "第一章");
        String ch2 = createChapter(courseId, U1, "第二章");

        HttpExchange list = call("GET", "/api/learn/courses/{id}/chapters", null, Map.of("id", courseId), null, U2);
        Map<String, Object> listBody = (Map<String, Object>) ((LearnTestExchange.CapturedResponse) list.response()).body();
        List<Map<String, Object>> items = (List<Map<String, Object>>) listBody.get("items");
        assertEquals(2, items.size());
        assertEquals(ch1, items.get(0).get("id"), "按 sort_index 定序");
        assertEquals(ch2, items.get(1).get("id"));

        HttpExchange updated = call("PUT", "/api/learn/chapters/{id}", null, Map.of("id", ch1),
                "{\"title\":\"第一章改\",\"sortIndex\":5,\"rev\":0}", U1);
        assertEquals(1, ((Map<String, Object>) ((LearnTestExchange.CapturedResponse) updated.response()).body()).get("rev"));
        expectFailure(ErrorCode.CONFLICT, "PUT", "/api/learn/chapters/{id}", null, Map.of("id", ch1),
                "{\"title\":\"x\",\"rev\":0}", U1);

        createLesson(ch1, U1, "课时", "reading");
        expectFailure(ErrorCode.CONFLICT, "DELETE", "/api/learn/chapters/{id}", null, Map.of("id", ch1), null, U1);
        // 非属主（family 可读）：章节写全 404
        expectFailure(ErrorCode.NOT_FOUND, "POST", "/api/learn/courses/{id}/chapters", null,
                Map.of("id", courseId), "{\"title\":\"越权章\"}", U2);
        expectFailure(ErrorCode.NOT_FOUND, "PUT", "/api/learn/chapters/{id}", null, Map.of("id", ch1),
                "{\"title\":\"x\",\"rev\":0}", U2);
        expectFailure(ErrorCode.NOT_FOUND, "DELETE", "/api/learn/chapters/{id}", null, Map.of("id", ch2), null, U2);
        // 清空课时后删除成功
        String lessonId = listLessonsOf(courseId, U1).get(0);
        call("DELETE", "/api/learn/lessons/{id}", null, Map.of("id", lessonId), null, U1);
        assertTrue(((LearnTestExchange.CapturedResponse) call("DELETE", "/api/learn/chapters/{id}", null,
                Map.of("id", ch1), null, U1).response()).isNoContent());
    }

    // ---------- 课时 ----------

    @Test
    @DisplayName("课时 CRUD：kind 七值校验（缺失 400/非法 422）+required 布尔/0-1+移课时+rev 锁")
    @SuppressWarnings("unchecked")
    void lessonKindAndMove() throws Exception {
        String courseId = createCourse(U1, "课时课", "family");
        String ch1 = createChapter(courseId, U1, "第一章");
        String ch2 = createChapter(courseId, U1, "第二章");

        expectFailure(ErrorCode.BAD_REQUEST, "POST", "/api/learn/chapters/{id}/lessons", null,
                Map.of("id", ch1), "{\"title\":\"x\"}", U1);
        expectFailure(ErrorCode.VALIDATION, "POST", "/api/learn/chapters/{id}/lessons", null,
                Map.of("id", ch1), "{\"title\":\"x\",\"kind\":\"podcast\"}", U1);

        HttpExchange created = call("POST", "/api/learn/chapters/{id}/lessons", null, Map.of("id", ch1),
                "{\"title\":\"阅读一\",\"kind\":\"reading\",\"required\":false,\"durationMinutes\":15}", U1);
        Map<String, Object> body = (Map<String, Object>) ((LearnTestExchange.CapturedResponse) created.response()).body();
        assertEquals("reading", body.get("kind"));
        assertEquals(0, body.get("required"), "required 布尔 false → 0");
        assertEquals(15, body.get("durationMinutes"));
        assertEquals(courseId, body.get("courseId"), "course_id 冗余自章节");
        expectFailure(ErrorCode.VALIDATION, "POST", "/api/learn/chapters/{id}/lessons", null,
                Map.of("id", ch1), "{\"title\":\"x\",\"kind\":\"reading\",\"durationMinutes\":-5}", U1);

        String lesson2 = createLesson(ch1, U1, "阅读二", "reading");
        HttpExchange moved = call("PUT", "/api/learn/lessons/{id}", null, Map.of("id", lesson2),
                "{\"chapterId\":\"" + ch2 + "\",\"rev\":0}", U1);
        Map<String, Object> movedBody = (Map<String, Object>) ((LearnTestExchange.CapturedResponse) moved.response()).body();
        assertEquals(ch2, movedBody.get("chapterId"));
        assertEquals(courseId, movedBody.get("courseId"), "同课程内移课时 course_id 不变");
        assertEquals(1, movedBody.get("rev"));
        expectFailure(ErrorCode.CONFLICT, "PUT", "/api/learn/lessons/{id}", null, Map.of("id", lesson2),
                "{\"rev\":0}", U1);
        expectFailure(ErrorCode.NOT_FOUND, "PUT", "/api/learn/lessons/{id}", null, Map.of("id", lesson2),
                "{\"chapterId\":\"no-such\",\"rev\":1}", U1);
        expectFailure(ErrorCode.NOT_FOUND, "PUT", "/api/learn/lessons/{id}", null, Map.of("id", lesson2),
                "{\"rev\":1}", U2);

        // 七值全量可建
        for (String kind : List.of("reading", "video", "audio", "quiz", "assignment", "exam", "external")) {
            HttpExchange ok = call("POST", "/api/learn/chapters/{id}/lessons", null, Map.of("id", ch2),
                    "{\"title\":\"k-" + kind + "\",\"kind\":\"" + kind + "\"}", U1);
            assertEquals(200, ((LearnTestExchange.CapturedResponse) ok.response()).status());
        }
    }

    @Test
    @DisplayName("删课时级联软删资源引用行；资源解引用不删源（仅引用行软删）")
    void lessonDeleteCascadesResources() throws Exception {
        String courseId = createCourse(U1, "级联课", "family");
        String chapterId = createChapter(courseId, U1, "第一章");
        String lessonId = createLesson(chapterId, U1, "视频课", "video");
        String resourceId = createResource(lessonId, U1, "media", "media:item-9");

        assertTrue(((LearnTestExchange.CapturedResponse) call("DELETE", "/api/learn/lessons/{id}", null,
                Map.of("id", lessonId), null, U1).response()).isNoContent());
        expectFailure(ErrorCode.NOT_FOUND, "GET", "/api/learn/lessons/{id}/resources", null,
                Map.of("id", lessonId), null, U1);
        assertNotNull(data.mapper(LessonResourceMapper.class).findById(resourceId).getDeletedAt(),
                "资源引用行级联软删（源域内容不动）");
    }

    // ---------- 资源 ----------

    @Test
    @DisplayName("资源引用：domain 七值/role 三值校验+ref 必填+默认 primary+DELETE 软删（解引用不删源）")
    @SuppressWarnings("unchecked")
    void resourceValidationAndDereference() throws Exception {
        String courseId = createCourse(U1, "资源课", "family");
        String chapterId = createChapter(courseId, U1, "第一章");
        String lessonId = createLesson(chapterId, U1, "视频课", "video");

        expectFailure(ErrorCode.BAD_REQUEST, "POST", "/api/learn/lessons/{id}/resources", null,
                Map.of("id", lessonId), "{\"resourceRef\":\"x\"}", U1);
        expectFailure(ErrorCode.VALIDATION, "POST", "/api/learn/lessons/{id}/resources", null,
                Map.of("id", lessonId), "{\"resourceDomain\":\"tiktok\",\"resourceRef\":\"x\"}", U1);
        expectFailure(ErrorCode.VALIDATION, "POST", "/api/learn/lessons/{id}/resources", null,
                Map.of("id", lessonId), "{\"resourceDomain\":\"media\",\"resourceRef\":\"x\",\"resourceRole\":\"editor\"}", U1);
        expectFailure(ErrorCode.BAD_REQUEST, "POST", "/api/learn/lessons/{id}/resources", null,
                Map.of("id", lessonId), "{\"resourceDomain\":\"media\"}", U1);

        HttpExchange created = call("POST", "/api/learn/lessons/{id}/resources", null, Map.of("id", lessonId),
                "{\"resourceDomain\":\"media\",\"resourceRef\":\"media:item-1\",\"note\":\"主视频\"}", U1);
        Map<String, Object> body = (Map<String, Object>) ((LearnTestExchange.CapturedResponse) created.response()).body();
        assertEquals("primary", body.get("resourceRole"), "role 默认 primary");
        assertEquals("media:item-1", body.get("resourceRef"));

        String resourceId = (String) body.get("id");
        HttpExchange listed = call("GET", "/api/learn/lessons/{id}/resources", null, Map.of("id", lessonId), null, U2);
        assertEquals(1, ((List<Object>) ((Map<String, Object>) ((LearnTestExchange.CapturedResponse) listed.response()).body()).get("items")).size());

        assertTrue(((LearnTestExchange.CapturedResponse) call("DELETE", "/api/learn/resources/{id}", null,
                Map.of("id", resourceId), null, U1).response()).isNoContent());
        HttpExchange afterDelete = call("GET", "/api/learn/lessons/{id}/resources", null, Map.of("id", lessonId), null, U1);
        assertEquals(0, ((List<Object>) ((Map<String, Object>) ((LearnTestExchange.CapturedResponse) afterDelete.response()).body()).get("items")).size());
        assertNotNull(data.mapper(LessonResourceMapper.class).findById(resourceId).getDeletedAt(),
                "解引用=软删引用行（不变式①：不删源）");
    }

    // ---------- 权限矩阵 ----------

    @Test
    @DisplayName("G16 归属矩阵：非属主对结构写全路由 404；404 消息与不存在同形（不泄露存在性）")
    void ownership404Matrix() throws Exception {
        String courseId = createCourse(U1, "权限课", "family");
        String chapterId = createChapter(courseId, U1, "第一章");
        String lessonId = createLesson(chapterId, U1, "课时", "reading");
        String resourceId = createResource(lessonId, U1, "media", "media:x");

        expectFailure(ErrorCode.NOT_FOUND, "PUT", "/api/learn/courses/{id}", null, Map.of("id", courseId),
                "{\"title\":\"x\",\"rev\":0}", U2);
        expectFailure(ErrorCode.NOT_FOUND, "DELETE", "/api/learn/courses/{id}", null, Map.of("id", courseId), null, U2);
        expectFailure(ErrorCode.NOT_FOUND, "POST", "/api/learn/courses/{id}/publish", null, Map.of("id", courseId), null, U2);
        expectFailure(ErrorCode.NOT_FOUND, "POST", "/api/learn/courses/{id}/archive", null, Map.of("id", courseId), null, U2);
        expectFailure(ErrorCode.NOT_FOUND, "POST", "/api/learn/courses/{id}/chapters", null,
                Map.of("id", courseId), "{\"title\":\"x\"}", U2);
        expectFailure(ErrorCode.NOT_FOUND, "PUT", "/api/learn/chapters/{id}", null, Map.of("id", chapterId),
                "{\"title\":\"x\",\"rev\":0}", U2);
        expectFailure(ErrorCode.NOT_FOUND, "DELETE", "/api/learn/chapters/{id}", null, Map.of("id", chapterId), null, U2);
        expectFailure(ErrorCode.NOT_FOUND, "POST", "/api/learn/chapters/{id}/lessons", null,
                Map.of("id", chapterId), "{\"title\":\"x\",\"kind\":\"reading\"}", U2);
        expectFailure(ErrorCode.NOT_FOUND, "PUT", "/api/learn/lessons/{id}", null, Map.of("id", lessonId),
                "{\"rev\":0}", U2);
        expectFailure(ErrorCode.NOT_FOUND, "DELETE", "/api/learn/lessons/{id}", null, Map.of("id", lessonId), null, U2);
        expectFailure(ErrorCode.NOT_FOUND, "POST", "/api/learn/lessons/{id}/resources", null,
                Map.of("id", lessonId), "{\"resourceDomain\":\"media\",\"resourceRef\":\"x\"}", U2);
        expectFailure(ErrorCode.NOT_FOUND, "DELETE", "/api/learn/resources/{id}", null, Map.of("id", resourceId), null, U2);

        // 404 消息同形：他人 private 课程与不存在课程均「课程不存在」
        String privateCourse = createCourse(U1, "私密课", "private");
        ApiException otherPrivate = expectFailure(ErrorCode.NOT_FOUND, "GET", "/api/learn/courses/{id}", null,
                Map.of("id", privateCourse), null, U2);
        ApiException missing = expectFailure(ErrorCode.NOT_FOUND, "GET", "/api/learn/courses/{id}", null,
                Map.of("id", "no-such-course"), null, U2);
        assertTrue(otherPrivate.getMessage().startsWith("课程不存在"), "非属主消息不得泄露存在性");
        assertEquals(missing.getMessage().replace("no-such-course", ""), otherPrivate.getMessage().replace(privateCourse, ""),
                "两类 404 消息模板必须同形");
    }

    @Test
    @DisplayName("可见性 §3.3：family 开放/shared 仅 active 成员/private 仅 owner；成员 removed 即失可见")
    void visibilitySharedAndPrivate() throws Exception {
        String familyCourse = createCourse(U1, "家庭课", "family");
        String sharedCourse = createCourse(U1, "共享课", "shared");
        String privateCourse = createCourse(U1, "私密课", "private");

        assertEquals(200, ((LearnTestExchange.CapturedResponse) call("GET", "/api/learn/courses/{id}", null,
                Map.of("id", familyCourse), null, U3).response()).status(), "family 对任何用户开放");
        expectFailure(ErrorCode.NOT_FOUND, "GET", "/api/learn/courses/{id}", null,
                Map.of("id", sharedCourse), null, U2);
        expectFailure(ErrorCode.NOT_FOUND, "GET", "/api/learn/courses/{id}", null,
                Map.of("id", privateCourse), null, U2);
        assertEquals(200, ((LearnTestExchange.CapturedResponse) call("GET", "/api/learn/courses/{id}", null,
                Map.of("id", privateCourse), null, U1).response()).status(), "owner 全权");

        seedMember(sharedCourse, U2, "student", "active");
        assertEquals(200, ((LearnTestExchange.CapturedResponse) call("GET", "/api/learn/courses/{id}", null,
                Map.of("id", sharedCourse), null, U2).response()).status(), "shared active 成员可见");
        HttpExchange memberList = call("GET", "/api/learn/courses", null, Map.of(), null, U2);
        assertEquals(1, ((List<Object>) ((Map<String, Object>) ((LearnTestExchange.CapturedResponse) memberList.response()).body()).get("items")).size(),
                "成员课程进成员列表（owner ∪ member）");

        replaceMemberStatus(sharedCourse, U2, "removed");
        expectFailure(ErrorCode.NOT_FOUND, "GET", "/api/learn/courses/{id}", null,
                Map.of("id", sharedCourse), null, U2);
        HttpExchange afterRemoved = call("GET", "/api/learn/courses", null, Map.of(), null, U2);
        assertEquals(0, ((List<Object>) ((Map<String, Object>) ((LearnTestExchange.CapturedResponse) afterRemoved.response()).body()).get("items")).size(),
                "removed 成员即失列表可见");
    }

    // ---------- 大纲树 ----------

    @Test
    @DisplayName("课程详情=大纲树：章节按 sortIndex+嵌套课时（LRN-03）")
    @SuppressWarnings("unchecked")
    void courseDetailOutlineTree() throws Exception {
        String courseId = createCourse(U1, "大纲课", "family");
        String ch1 = createChapter(courseId, U1, "第一章");
        createChapter(courseId, U1, "第二章");
        String lessonA = createLesson(ch1, U1, "A 课时", "reading");
        String lessonB = createLesson(ch1, U1, "B 课时", "video");
        // 显式把 A 的 sortIndex 推到 B 之后（验证按 sort_index 排序而非创建序）
        call("PUT", "/api/learn/lessons/{id}", null, Map.of("id", lessonA),
                "{\"sortIndex\":5,\"rev\":0}", U1);

        HttpExchange detail = call("GET", "/api/learn/courses/{id}", null, Map.of("id", courseId), null, U2);
        Map<String, Object> body = (Map<String, Object>) ((LearnTestExchange.CapturedResponse) detail.response()).body();
        List<Map<String, Object>> chapters = (List<Map<String, Object>>) body.get("chapters");
        assertEquals(2, chapters.size());
        assertEquals(ch1, chapters.get(0).get("id"));
        List<Map<String, Object>> lessons = (List<Map<String, Object>>) chapters.get(0).get("lessons");
        assertEquals(2, lessons.size());
        assertEquals(lessonB, lessons.get(0).get("id"), "课时按 sort_index 排序");
        assertEquals("video", lessons.get(0).get("kind"));
        assertEquals(List.of(), chapters.get(1).get("lessons"));
    }

    // ---------- 路由注册完整性 ----------

    @Test
    @DisplayName("路由注册完整性：课程结构组 13 路径族 18 方法路由全部注册")
    void courseRoutesAllRegistered() {
        String[][] routes = {
                {"GET", "/api/learn/courses"},
                {"POST", "/api/learn/courses"},
                {"GET", "/api/learn/courses/{id}"},
                {"PUT", "/api/learn/courses/{id}"},
                {"DELETE", "/api/learn/courses/{id}"},
                {"POST", "/api/learn/courses/{id}/publish"},
                {"POST", "/api/learn/courses/{id}/archive"},
                {"GET", "/api/learn/courses/{id}/chapters"},
                {"POST", "/api/learn/courses/{id}/chapters"},
                {"PUT", "/api/learn/chapters/{id}"},
                {"DELETE", "/api/learn/chapters/{id}"},
                {"GET", "/api/learn/chapters/{id}/lessons"},
                {"POST", "/api/learn/chapters/{id}/lessons"},
                {"PUT", "/api/learn/lessons/{id}"},
                {"DELETE", "/api/learn/lessons/{id}"},
                {"GET", "/api/learn/lessons/{id}/resources"},
                {"POST", "/api/learn/lessons/{id}/resources"},
                {"DELETE", "/api/learn/resources/{id}"},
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

    private String createChapter(String courseId, String userId, String title) throws Exception {
        HttpExchange created = call("POST", "/api/learn/courses/{id}/chapters", null, Map.of("id", courseId),
                "{\"title\":\"" + title + "\"}", userId);
        assertEquals(200, ((LearnTestExchange.CapturedResponse) created.response()).status());
        return (String) ((Map<String, Object>) ((LearnTestExchange.CapturedResponse) created.response()).body()).get("id");
    }

    private String createLesson(String chapterId, String userId, String title, String kind) throws Exception {
        HttpExchange created = call("POST", "/api/learn/chapters/{id}/lessons", null, Map.of("id", chapterId),
                "{\"title\":\"" + title + "\",\"kind\":\"" + kind + "\"}", userId);
        assertEquals(200, ((LearnTestExchange.CapturedResponse) created.response()).status());
        return (String) ((Map<String, Object>) ((LearnTestExchange.CapturedResponse) created.response()).body()).get("id");
    }

    private String createResource(String lessonId, String userId, String domain, String ref) throws Exception {
        HttpExchange created = call("POST", "/api/learn/lessons/{id}/resources", null, Map.of("id", lessonId),
                "{\"resourceDomain\":\"" + domain + "\",\"resourceRef\":\"" + ref + "\"}", userId);
        assertEquals(200, ((LearnTestExchange.CapturedResponse) created.response()).status());
        return (String) ((Map<String, Object>) ((LearnTestExchange.CapturedResponse) created.response()).body()).get("id");
    }

    private List<String> listLessonsOf(String courseId, String userId) throws Exception {
        HttpExchange chapters = call("GET", "/api/learn/courses/{id}/chapters", null, Map.of("id", courseId), null, userId);
        List<Map<String, Object>> chapterItems = (List<Map<String, Object>>) ((Map<String, Object>) ((LearnTestExchange.CapturedResponse) chapters.response()).body()).get("items");
        List<String> lessonIds = new java.util.ArrayList<>();
        for (Map<String, Object> chapter : chapterItems) {
            HttpExchange lessons = call("GET", "/api/learn/chapters/{id}/lessons", null,
                    Map.of("id", (String) chapter.get("id")), null, userId);
            for (Map<String, Object> lesson : (List<Map<String, Object>>) ((Map<String, Object>) ((LearnTestExchange.CapturedResponse) lessons.response()).body()).get("items")) {
                lessonIds.add((String) lesson.get("id"));
            }
        }
        return lessonIds;
    }

    private void seedMember(String courseId, String userId, String role, String status) {
        CourseMember member = new CourseMember();
        member.setId(UUID.randomUUID().toString());
        member.setCourseId(courseId);
        member.setUserId(userId);
        member.setRole(role);
        member.setStatus(status);
        member.setUpdatedAt(LocalDateTime.now());
        member.setRev(0);
        member.setDeletedAt(null);
        data.mapper(CourseMemberMapper.class).insert(member);
    }

    private CourseMember memberRow(String courseId, String userId) {
        return data.mapper(CourseMemberMapper.class).findByCourseAndUser(courseId, userId);
    }

    private CourseMember replaceMemberStatus(String courseId, String userId, String status) {
        CourseMember member = memberRow(courseId, userId);
        member.setStatus(status);
        member.setRev(member.getRev() + 1);
        member.setUpdatedAt(LocalDateTime.now());
        data.mapper(CourseMemberMapper.class).update(member);
        return member;
    }
}

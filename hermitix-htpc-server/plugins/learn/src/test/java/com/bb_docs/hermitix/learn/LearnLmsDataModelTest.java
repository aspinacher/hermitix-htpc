package com.bb_docs.hermitix.learn;

import com.bb_docs.hermitix.learn.mapper.AnswerMapper;
import com.bb_docs.hermitix.learn.mapper.AssignmentMapper;
import com.bb_docs.hermitix.learn.mapper.AttemptMapper;
import com.bb_docs.hermitix.learn.mapper.ChapterMapper;
import com.bb_docs.hermitix.learn.mapper.CourseMapper;
import com.bb_docs.hermitix.learn.mapper.CourseMemberMapper;
import com.bb_docs.hermitix.learn.mapper.EnrollmentMapper;
import com.bb_docs.hermitix.learn.mapper.ExamMapper;
import com.bb_docs.hermitix.learn.mapper.LearnMappers;
import com.bb_docs.hermitix.learn.mapper.LessonMapper;
import com.bb_docs.hermitix.learn.mapper.LessonProgressMapper;
import com.bb_docs.hermitix.learn.mapper.LessonResourceMapper;
import com.bb_docs.hermitix.learn.mapper.LmsMappers;
import com.bb_docs.hermitix.learn.mapper.QuestionMapper;
import com.bb_docs.hermitix.learn.mapper.SubmissionMapper;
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
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import java.sql.SQLException;
import java.time.LocalDateTime;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

/** G6 LMS · B1 数据模型批 H2 实证（分册1 §6 B1 口径）：V1-V6 迁移全 success（now at version 6；
 * V6=LRN-01 课程分类/标签/难度增量）+ 13 表结构读写 + uk 正反 + 幂等 upsert + 双库纪律（无外键/独立索引/TINYINT/TEXT 方言项）。
 * 夹具 = LearnH2DataAccess（真实 Flyway + MODE=MySQL + 生产 mapper XML），惯例同 LearnDeckShareTest。
 * B1 只做数据层：端点/同步/聚合口径属 B2-B4，不在本类。 */
class LearnLmsDataModelTest {

    private LearnH2DataAccess data;
    private org.flywaydb.core.api.output.MigrateResult migration;

    @BeforeEach
    void setUp() {
        data = LearnH2DataAccess.start();
        migration = data.migrate(List.of(LearnH2DataAccess.MIGRATION_LOCATION), LearnH2DataAccess.HISTORY_TABLE);
        data.registerMappers(LearnMappers.all());
        data.registerMappers(LmsMappers.all());
        data.assertMappersRegistered(LearnMappers.all());
        data.assertMappersRegistered(LmsMappers.all());
    }

    @AfterEach
    void tearDown() {
        if (data != null) {
            data.close();
        }
    }

    // ---------- 迁移 H2 实证 ----------

    @Test
    @DisplayName("迁移 H2 实证：V1-V6 全 success + now at version 6（无 V7 以上行）")
    void migrationV5AppliedOnH2() throws Exception {
        assertTrue(migration.success, "Flyway 迁移必须成功");
        List<String> applied = new ArrayList<>();
        try (var conn = data.dataSource().getConnection();
             var st = conn.createStatement();
             var rs = st.executeQuery("SELECT \"version\", \"success\" FROM \"flyway_schema_history_learn_test\" WHERE \"type\" = 'SQL' ORDER BY \"installed_rank\"")) {
            while (rs.next()) {
                assertTrue(rs.getBoolean(2), "V" + rs.getString(1) + " history success 必须为 true");
                applied.add(rs.getString(1));
            }
        }
        assertEquals(List.of("1", "2", "3", "4", "5", "6"), applied, "V1-V6 必须全部应用且无更多版本");
    }

    @Test
    @DisplayName("13 表结构：全存在且列数照分册1 §2.1 DDL 草案+V6 增量（合计 152 列）")
    void thirteenTableStructures() throws Exception {
        Map<String, Integer> expected = new LinkedHashMap<>();
        // V5 DDL 16 列 + V6 LRN-01 增量 3 列（category/tags/difficulty）= 19
        expected.put("LEARN_COURSE", 19);
        expected.put("LEARN_CHAPTER", 7);
        expected.put("LEARN_LESSON", 11);
        expected.put("LEARN_LESSON_RESOURCE", 10);
        expected.put("LEARN_ENROLLMENT", 9);
        expected.put("LEARN_LESSON_PROGRESS", 11);
        expected.put("LEARN_COURSE_MEMBER", 8);
        expected.put("LEARN_ASSIGNMENT", 12);
        expected.put("LEARN_SUBMISSION", 17);
        expected.put("LEARN_EXAM", 14);
        expected.put("LEARN_QUESTION", 12);
        expected.put("LEARN_ATTEMPT", 12);
        expected.put("LEARN_ANSWER", 10);
        int total = 0;
        try (var conn = data.dataSource().getConnection(); var st = conn.createStatement()) {
            for (Map.Entry<String, Integer> entry : expected.entrySet()) {
                try (var rs = st.executeQuery("SELECT COUNT(*) FROM information_schema.columns WHERE UPPER(table_name) = '" + entry.getKey() + "'")) {
                    rs.next();
                    assertEquals(entry.getValue().intValue(), rs.getInt(1), entry.getKey() + " 列数与 DDL（V5+V6）不符");
                }
                total += entry.getValue();
            }
            try (var rs = st.executeQuery("SELECT COUNT(*) FROM information_schema.tables WHERE UPPER(table_name) IN ('LEARN_COURSE', 'LEARN_CHAPTER', 'LEARN_LESSON', 'LEARN_LESSON_RESOURCE', 'LEARN_ENROLLMENT', 'LEARN_LESSON_PROGRESS', 'LEARN_COURSE_MEMBER', 'LEARN_ASSIGNMENT', 'LEARN_SUBMISSION', 'LEARN_EXAM', 'LEARN_QUESTION', 'LEARN_ATTEMPT', 'LEARN_ANSWER')")) {
                rs.next();
                assertEquals(13, rs.getInt(1), "13 张 LMS 表必须全部存在");
            }
        }
        assertEquals(152, total);
    }

    @Test
    @DisplayName("双库纪律：零外键（TABLE_CONSTRAINTS/REFERENTIAL_CONSTRAINTS）+ 孤儿引用可写实证")
    void noForeignKeyConstraints() throws Exception {
        try (var conn = data.dataSource().getConnection(); var st = conn.createStatement()) {
            try (var rs = st.executeQuery("SELECT COUNT(*) FROM information_schema.TABLE_CONSTRAINTS WHERE CONSTRAINT_TYPE = 'FOREIGN KEY'")) {
                rs.next();
                assertEquals(0, rs.getInt(1), "V5 不得建外键（双库纪律，V4 头注同口径）");
            }
            try (var rs = st.executeQuery("SELECT COUNT(*) FROM information_schema.REFERENTIAL_CONSTRAINTS")) {
                rs.next();
                assertEquals(0, rs.getInt(1), "REFERENTIAL_CONSTRAINTS 必须为空");
            }
            // 孤儿引用行为实证：chapter_id/course_id 指向不存在的行仍可写（无外键）
            st.execute("INSERT INTO learn_lesson (id, chapter_id, course_id, title, kind) VALUES ('orphan-l', 'no-such-chapter', 'no-such-course', '孤儿课时', 'reading')");
            st.execute("DELETE FROM learn_lesson WHERE id = 'orphan-l'");
        }
    }

    // ---------- 13 表全链读写 ----------

    @Test
    @DisplayName("13 表读写：全链插入 + 字段回读（TEXT 长内容/TINYINT/时间戳）+ 列表查询 + update + 删除")
    void fullChainReadWriteViaMappers() {
        LocalDateTime t0 = LocalDateTime.of(2026, 12, 16, 10, 0, 0);
        LocalDateTime t1 = LocalDateTime.of(2026, 12, 17, 18, 30, 0);
        CourseMapper courses = data.mapper(CourseMapper.class);
        ChapterMapper chapters = data.mapper(ChapterMapper.class);
        LessonMapper lessons = data.mapper(LessonMapper.class);
        LessonResourceMapper resources = data.mapper(LessonResourceMapper.class);
        EnrollmentMapper enrollments = data.mapper(EnrollmentMapper.class);
        LessonProgressMapper progress = data.mapper(LessonProgressMapper.class);
        CourseMemberMapper members = data.mapper(CourseMemberMapper.class);
        AssignmentMapper assignments = data.mapper(AssignmentMapper.class);
        SubmissionMapper submissions = data.mapper(SubmissionMapper.class);
        ExamMapper exams = data.mapper(ExamMapper.class);
        QuestionMapper questions = data.mapper(QuestionMapper.class);
        AttemptMapper attempts = data.mapper(AttemptMapper.class);
        AnswerMapper answers = data.mapper(AnswerMapper.class);

        Course course = new Course();
        course.setId("c1");
        course.setOwnerUserId("u1");
        course.setTitle("高等数学");
        course.setDescription("含微积分与线性代数".repeat(50));
        course.setSubject("math");
        course.setGradeLevel("G10");
        course.setStatus("draft");
        course.setVisibility("family");
        course.setEstimatedMinutes(120);
        course.setCreatedAt(t0);
        course.setUpdatedAt(t0);
        course.setRev(0);
        assertEquals(1, courses.insert(course));

        Chapter chapter = new Chapter();
        chapter.setId("ch1");
        chapter.setCourseId("c1");
        chapter.setTitle("第一章 极限");
        chapter.setSortIndex(0);
        chapter.setUpdatedAt(t0);
        chapter.setRev(0);
        chapters.insert(chapter);

        Lesson lesson = new Lesson();
        lesson.setId("l1");
        lesson.setChapterId("ch1");
        lesson.setCourseId("c1");
        lesson.setTitle("函数的连续性");
        lesson.setKind("reading");
        lesson.setSortIndex(0);
        lesson.setDurationMinutes(30);
        lesson.setRequired(1);
        lesson.setUpdatedAt(t0);
        lesson.setRev(0);
        lessons.insert(lesson);

        LessonResource resource = new LessonResource();
        resource.setId("r1");
        resource.setLessonId("l1");
        resource.setResourceDomain("media");
        resource.setResourceRef("media-item-42");
        resource.setResourceRole("primary");
        resource.setSortIndex(0);
        resource.setNote("引入视频");
        resource.setUpdatedAt(t0);
        resource.setRev(0);
        resources.insert(resource);

        Enrollment enrollment = new Enrollment();
        enrollment.setId("e1");
        enrollment.setCourseId("c1");
        enrollment.setUserId("u1");
        enrollment.setStatus("active");
        enrollment.setEnrolledAt(t0);
        enrollment.setUpdatedAt(t0);
        enrollment.setRev(0);
        enrollments.insert(enrollment);

        LessonProgress lessonProgress = new LessonProgress();
        lessonProgress.setId("p1");
        lessonProgress.setEnrollmentId("e1");
        lessonProgress.setLessonId("l1");
        lessonProgress.setStatus("in_progress");
        lessonProgress.setProgressPercent(40);
        lessonProgress.setPositionStr("00:12:34");
        lessonProgress.setStartedAt(t0);
        lessonProgress.setUpdatedAt(t0);
        lessonProgress.setRev(0);
        progress.insert(lessonProgress);

        CourseMember member = new CourseMember();
        member.setId("m1");
        member.setCourseId("c1");
        member.setUserId("u1");
        member.setRole("owner");
        member.setStatus("active");
        member.setUpdatedAt(t0);
        member.setRev(0);
        members.insert(member);

        Assignment assignment = new Assignment();
        assignment.setId("a1");
        assignment.setCourseId("c1");
        assignment.setLessonId("l1");
        assignment.setTitle("极限练习");
        assignment.setSubmissionType("text");
        assignment.setDueAt(t1);
        assignment.setMaxScore(100);
        assignment.setAllowLate(0);
        assignment.setUpdatedAt(t0);
        assignment.setRev(0);
        assignments.insert(assignment);

        Submission submission = new Submission();
        submission.setId("s1");
        submission.setAssignmentId("a1");
        submission.setEnrollmentId("e1");
        submission.setUserId("u1");
        submission.setVersion(1);
        submission.setContentText("作业正文：epsilon-delta 定义");
        submission.setStatus("draft");
        submission.setUpdatedAt(t0);
        submission.setRev(0);
        submissions.insert(submission);

        Exam exam = new Exam();
        exam.setId("x1");
        exam.setCourseId("c1");
        exam.setTitle("期中考试");
        exam.setDurationMinutes(60);
        exam.setMaxScore(100);
        exam.setPassScore(60);
        exam.setAttemptsAllowed(2);
        exam.setOpenAt(t0);
        exam.setCloseAt(t1);
        exam.setShuffleQuestions(0);
        exam.setUpdatedAt(t0);
        exam.setRev(0);
        exams.insert(exam);

        Question question = new Question();
        question.setId("q1");
        question.setExamId("x1");
        question.setKind("single_choice");
        question.setStem("sin(x)/x 当 x 趋于 0 时的极限是？");
        question.setOptionsJson("[{\"key\":\"A\",\"text\":\"1\"}]");
        question.setAnswerJson("[\"A\"]");
        question.setScore(5);
        question.setSortIndex(0);
        question.setUpdatedAt(t0);
        question.setRev(0);
        questions.insert(question);

        Attempt attempt = new Attempt();
        attempt.setId("at1");
        attempt.setExamId("x1");
        attempt.setUserId("u1");
        attempt.setAttemptNo(1);
        attempt.setStatus("in_progress");
        attempt.setStartedAt(t0);
        attempt.setUpdatedAt(t0);
        attempt.setRev(0);
        attempts.insert(attempt);

        Answer answer = new Answer();
        answer.setId("an1");
        answer.setAttemptId("at1");
        answer.setQuestionId("q1");
        answer.setResponseJson("[\"A\"]");
        answer.setUpdatedAt(t0);
        answer.setRev(0);
        answers.insert(answer);

        // ---------- 回读 round-trip ----------
        Course courseBack = courses.findById("c1");
        assertNotNull(courseBack);
        assertEquals("高等数学", courseBack.getTitle());
        assertEquals("含微积分与线性代数".repeat(50), courseBack.getDescription(), "TEXT 长内容回读");
        assertEquals(t0, courseBack.getCreatedAt());
        assertEquals(Integer.valueOf(120), courseBack.getEstimatedMinutes());
        assertEquals(Integer.valueOf(0), courseBack.getRev());

        Lesson lessonBack = lessons.findById("l1");
        assertEquals("reading", lessonBack.getKind());
        assertEquals(Integer.valueOf(1), lessonBack.getRequired(), "TINYINT 回读");
        assertEquals("c1", lessonBack.getCourseId(), "冗余 course_id 列");

        Submission submissionBack = submissions.findById("s1");
        assertEquals("作业正文：epsilon-delta 定义", submissionBack.getContentText());
        assertEquals(Integer.valueOf(1), submissionBack.getVersion());

        Question questionBack = questions.findById("q1");
        assertEquals("[{\"key\":\"A\",\"text\":\"1\"}]", questionBack.getOptionsJson(), "options_json TEXT 回读");
        assertEquals("[\"A\"]", questionBack.getAnswerJson());

        // ---------- 列表查询 ----------
        assertEquals(1, chapters.listByCourseId("c1").size());
        assertEquals(1, lessons.listByChapterId("ch1").size());
        assertEquals(1, lessons.listByCourseId("c1").size());
        assertEquals(1, resources.listByLessonId("l1").size());
        assertEquals(1, enrollments.listByCourseId("c1").size());
        assertEquals(1, enrollments.listByUserId("u1").size());
        assertEquals(1, progress.listByEnrollmentId("e1").size());
        assertEquals(1, members.listByCourseId("c1").size());
        assertEquals(1, members.listByUserId("u1").size());
        assertEquals(1, assignments.listByCourseId("c1").size());
        assertEquals(1, submissions.listByAssignmentId("a1").size());
        assertEquals(1, exams.listByCourseId("c1").size());
        assertEquals(1, questions.listByExamId("x1").size());
        assertEquals(1, attempts.listByExamIdAndUserId("x1", "u1").size());
        assertEquals(1, answers.listByAttemptId("at1").size());

        // ---------- update + 软删列可用性 ----------
        course.setStatus("published");
        course.setPublishedAt(t0.plusHours(1));
        course.setRev(1);
        course.setUpdatedAt(t0.plusHours(1));
        assertEquals(1, courses.update(course));
        Course published = courses.findById("c1");
        assertEquals("published", published.getStatus());
        assertEquals(t0.plusHours(1), published.getPublishedAt());
        assertEquals(Integer.valueOf(1), published.getRev());

        course.setDeletedAt(t1);
        assertEquals(1, courses.update(course));
        assertNotNull(courses.findById("c1").getDeletedAt(), "deleted_at 软删列可写可读");

        // ---------- delete ----------
        assertEquals(1, resources.deleteById("r1"));
        assertNull(resources.findById("r1"));
        assertEquals(1, answers.deleteById("an1"));
        assertNull(answers.findById("an1"));
    }

    // ---------- uk 正反 + 幂等 upsert ----------

    @Test
    @DisplayName("enrollment uk 正反：重复 (course_id,user_id) 被拒 + upsert 幂等命中原行 id")
    void enrollmentUkAndUpsert() throws Exception {
        EnrollmentMapper enrollments = data.mapper(EnrollmentMapper.class);
        Enrollment first = new Enrollment();
        first.setId("e1");
        first.setCourseId("c1");
        first.setUserId("u1");
        first.setStatus("active");
        first.setEnrolledAt(LocalDateTime.of(2026, 12, 16, 9, 0));
        first.setUpdatedAt(LocalDateTime.of(2026, 12, 16, 9, 0));
        first.setRev(0);
        enrollments.insert(first);

        // 反例：直连 JDBC 绕过 upsert，uk_learn_enroll 必须拒重
        try (var conn = data.dataSource().getConnection(); var st = conn.createStatement()) {
            assertThrows(SQLException.class, () -> st.execute(
                    "INSERT INTO learn_enrollment (id, course_id, user_id, status, rev) VALUES ('e2', 'c1', 'u1', 'active', 0)"),
                    "uk_learn_enroll 必须拒绝重复 (course_id,user_id)");
        }

        // 正例：upsert 幂等——同 uk 不同 id 命中原行（保留原行 id）并更新状态
        Enrollment again = new Enrollment();
        again.setId("e2");
        again.setCourseId("c1");
        again.setUserId("u1");
        again.setStatus("completed");
        again.setCompletedAt(LocalDateTime.of(2026, 12, 16, 10, 0));
        again.setUpdatedAt(LocalDateTime.of(2026, 12, 16, 10, 0));
        again.setRev(1);
        enrollments.upsert(again);
        assertEquals(1, enrollments.listByCourseId("c1").size(), "upsert 不得产生第二行");
        Enrollment row = enrollments.findByCourseAndUser("c1", "u1");
        assertEquals("e1", row.getId(), "upsert 命中必须保留原行 id");
        assertEquals("completed", row.getStatus());
        assertEquals(Integer.valueOf(1), row.getRev());

        // uk 按对生效：同课程不同用户仍可插入
        Enrollment other = new Enrollment();
        other.setId("e3");
        other.setCourseId("c1");
        other.setUserId("u2");
        other.setStatus("active");
        other.setUpdatedAt(LocalDateTime.of(2026, 12, 16, 9, 0));
        other.setRev(0);
        enrollments.insert(other);
        assertEquals(2, enrollments.listByCourseId("c1").size());
    }

    @Test
    @DisplayName("lesson_progress uk 正反：重复 (enrollment_id,lesson_id) 被拒 + upsert 进度更新")
    void lessonProgressUkAndUpsert() throws Exception {
        LessonProgressMapper progress = data.mapper(LessonProgressMapper.class);
        LessonProgress p1 = new LessonProgress();
        p1.setId("p1");
        p1.setEnrollmentId("e1");
        p1.setLessonId("l1");
        p1.setStatus("in_progress");
        p1.setProgressPercent(40);
        p1.setPositionStr("00:12:34");
        p1.setStartedAt(LocalDateTime.of(2026, 12, 16, 9, 0));
        p1.setUpdatedAt(LocalDateTime.of(2026, 12, 16, 9, 0));
        p1.setRev(0);
        progress.insert(p1);

        try (var conn = data.dataSource().getConnection(); var st = conn.createStatement()) {
            assertThrows(SQLException.class, () -> st.execute(
                    "INSERT INTO learn_lesson_progress (id, enrollment_id, lesson_id, status, progress_percent, rev) VALUES ('p2', 'e1', 'l1', 'completed', 100, 0)"),
                    "uk_learn_lp 必须拒绝重复 (enrollment_id,lesson_id)");
        }

        LessonProgress again = new LessonProgress();
        again.setId("p2");
        again.setEnrollmentId("e1");
        again.setLessonId("l1");
        again.setStatus("completed");
        again.setProgressPercent(100);
        again.setPositionStr("00:30:00");
        again.setCompletedAt(LocalDateTime.of(2026, 12, 16, 10, 0));
        again.setUpdatedAt(LocalDateTime.of(2026, 12, 16, 10, 0));
        again.setRev(1);
        progress.upsert(again);
        assertEquals(1, progress.listByEnrollmentId("e1").size());
        LessonProgress row = progress.findByEnrollmentAndLesson("e1", "l1");
        assertEquals("p1", row.getId());
        assertEquals("completed", row.getStatus());
        assertEquals(Integer.valueOf(100), row.getProgressPercent());
        assertEquals("00:30:00", row.getPositionStr());
    }

    @Test
    @DisplayName("course_member uk 正反：重复 (course_id,user_id) 被拒 + upsert 改角色")
    void courseMemberUkAndUpsert() throws Exception {
        CourseMemberMapper members = data.mapper(CourseMemberMapper.class);
        CourseMember owner = new CourseMember();
        owner.setId("m1");
        owner.setCourseId("c1");
        owner.setUserId("u1");
        owner.setRole("owner");
        owner.setStatus("active");
        owner.setUpdatedAt(LocalDateTime.of(2026, 12, 16, 9, 0));
        owner.setRev(0);
        members.insert(owner);

        CourseMember invited = new CourseMember();
        invited.setId("m2");
        invited.setCourseId("c1");
        invited.setUserId("u2");
        invited.setRole("student");
        invited.setStatus("invited");
        invited.setUpdatedAt(LocalDateTime.of(2026, 12, 16, 9, 0));
        invited.setRev(0);
        members.upsert(invited);

        try (var conn = data.dataSource().getConnection(); var st = conn.createStatement()) {
            assertThrows(SQLException.class, () -> st.execute(
                    "INSERT INTO learn_course_member (id, course_id, user_id, role, status, rev) VALUES ('m3', 'c1', 'u2', 'teacher', 'active', 0)"),
                    "uk_learn_cm 必须拒绝重复 (course_id,user_id)");
        }

        CourseMember promote = new CourseMember();
        promote.setId("m3");
        promote.setCourseId("c1");
        promote.setUserId("u2");
        promote.setRole("teacher");
        promote.setStatus("active");
        promote.setUpdatedAt(LocalDateTime.of(2026, 12, 16, 10, 0));
        promote.setRev(1);
        members.upsert(promote);
        assertEquals(1, members.listByUserId("u2").size(), "upsert 不得产生第二成员行");
        CourseMember row = members.findByCourseAndUser("c1", "u2");
        assertEquals("m2", row.getId());
        assertEquals("teacher", row.getRole());
        assertEquals("active", row.getStatus());
        assertEquals(2, members.listByCourseId("c1").size());
    }

    @Test
    @DisplayName("submission uk 正反：重复 (assignment_id,user_id,version) 被拒 + version 升序留史")
    void submissionUkVersion() throws Exception {
        SubmissionMapper submissions = data.mapper(SubmissionMapper.class);
        LocalDateTime t0 = LocalDateTime.of(2026, 12, 16, 9, 0);
        Submission v1 = new Submission();
        v1.setId("s1");
        v1.setAssignmentId("a1");
        v1.setEnrollmentId("e1");
        v1.setUserId("u1");
        v1.setVersion(1);
        v1.setContentText("初稿");
        v1.setStatus("submitted");
        v1.setSubmittedAt(t0);
        v1.setUpdatedAt(t0);
        v1.setRev(0);
        submissions.insert(v1);

        try (var conn = data.dataSource().getConnection(); var st = conn.createStatement()) {
            assertThrows(SQLException.class, () -> st.execute(
                    "INSERT INTO learn_submission (id, assignment_id, enrollment_id, user_id, version, status, rev) VALUES ('s2', 'a1', 'e1', 'u1', 1, 'submitted', 0)"),
                    "uk_learn_sub 必须拒绝重复 (assignment_id,user_id,version)");
        }

        Submission v2 = new Submission();
        v2.setId("s3");
        v2.setAssignmentId("a1");
        v2.setEnrollmentId("e1");
        v2.setUserId("u1");
        v2.setVersion(2);
        v2.setContentText("重做稿");
        v2.setStatus("draft");
        v2.setUpdatedAt(t0);
        v2.setRev(0);
        submissions.insert(v2);

        Submission found = submissions.findByAssignmentAndUserAndVersion("a1", "u1", 2);
        assertNotNull(found);
        assertEquals("s3", found.getId());
        List<Submission> history = submissions.listByAssignmentId("a1");
        assertEquals(2, history.size());
        assertEquals("s1", history.get(0).getId(), "version 升序保留历史（LRN-07 重做）");
        assertEquals("s3", history.get(1).getId());
    }

    @Test
    @DisplayName("attempt uk 正反：重复 (exam_id,user_id,attempt_no) 被拒 + attempt_no 升序")
    void attemptUkAttemptNo() throws Exception {
        AttemptMapper attempts = data.mapper(AttemptMapper.class);
        LocalDateTime t0 = LocalDateTime.of(2026, 12, 16, 9, 0);
        Attempt a1 = new Attempt();
        a1.setId("at1");
        a1.setExamId("x1");
        a1.setUserId("u1");
        a1.setAttemptNo(1);
        a1.setStatus("submitted");
        a1.setStartedAt(t0);
        a1.setSubmittedAt(t0);
        a1.setDurationUsedSec(1800);
        a1.setScore(88);
        a1.setUpdatedAt(t0);
        a1.setRev(0);
        attempts.insert(a1);

        try (var conn = data.dataSource().getConnection(); var st = conn.createStatement()) {
            assertThrows(SQLException.class, () -> st.execute(
                    "INSERT INTO learn_attempt (id, exam_id, user_id, attempt_no, status, rev) VALUES ('at2', 'x1', 'u1', 1, 'in_progress', 0)"),
                    "uk_learn_attempt 必须拒绝重复 (exam_id,user_id,attempt_no)");
        }

        Attempt a2 = new Attempt();
        a2.setId("at3");
        a2.setExamId("x1");
        a2.setUserId("u1");
        a2.setAttemptNo(2);
        a2.setStatus("in_progress");
        a2.setStartedAt(t0);
        a2.setUpdatedAt(t0);
        a2.setRev(0);
        attempts.insert(a2);

        List<Attempt> ordered = attempts.listByExamIdAndUserId("x1", "u1");
        assertEquals(2, ordered.size());
        assertEquals("at1", ordered.get(0).getId());
        assertEquals("at3", ordered.get(1).getId());

        // uk 按 (exam,user,attempt_no) 生效：同考试不同用户 attempt_no=1 仍可插入
        Attempt otherUser = new Attempt();
        otherUser.setId("at4");
        otherUser.setExamId("x1");
        otherUser.setUserId("u2");
        otherUser.setAttemptNo(1);
        otherUser.setStatus("in_progress");
        otherUser.setStartedAt(t0);
        otherUser.setUpdatedAt(t0);
        otherUser.setRev(0);
        attempts.insert(otherUser);
        assertEquals(1, attempts.listByExamIdAndUserId("x1", "u2").size());
    }

    @Test
    @DisplayName("answer uk 正反：重复 (attempt_id,question_id) 被拒 + upsert 增量保存")
    void answerUkAndUpsert() throws Exception {
        AnswerMapper answers = data.mapper(AnswerMapper.class);
        LocalDateTime t0 = LocalDateTime.of(2026, 12, 16, 9, 0);
        Answer an1 = new Answer();
        an1.setId("an1");
        an1.setAttemptId("at1");
        an1.setQuestionId("q1");
        an1.setResponseJson("resp-a");
        an1.setUpdatedAt(t0);
        an1.setRev(0);
        answers.insert(an1);

        try (var conn = data.dataSource().getConnection(); var st = conn.createStatement()) {
            assertThrows(SQLException.class, () -> st.execute(
                    "INSERT INTO learn_answer (id, attempt_id, question_id, response_json, rev) VALUES ('an2', 'at1', 'q1', 'resp-dup', 0)"),
                    "uk_learn_answer 必须拒绝重复 (attempt_id,question_id)");
        }

        Answer again = new Answer();
        again.setId("an2");
        again.setAttemptId("at1");
        again.setQuestionId("q1");
        again.setResponseJson("resp-c");
        again.setAwardedScore(5);
        again.setGradedBy("u1");
        again.setGradedAt(t0);
        again.setUpdatedAt(t0);
        again.setRev(1);
        answers.upsert(again);
        assertEquals(1, answers.listByAttemptId("at1").size(), "增量保存不得产生第二行");
        Answer row = answers.findByAttemptAndQuestion("at1", "q1");
        assertEquals("an1", row.getId());
        assertEquals("resp-c", row.getResponseJson());
        assertEquals(Integer.valueOf(5), row.getAwardedScore());
        assertEquals("u1", row.getGradedBy());

        // 不同题目仍可插入
        Answer an3 = new Answer();
        an3.setId("an4");
        an3.setAttemptId("at1");
        an3.setQuestionId("q2");
        an3.setResponseJson("resp-d");
        an3.setUpdatedAt(t0);
        an3.setRev(0);
        answers.insert(an3);
        assertEquals(2, answers.listByAttemptId("at1").size());
    }

    // ---------- 双库方言项（H2 侧实证） ----------

    @Test
    @DisplayName("方言项 H2 实证：TINYINT/DEFAULT 生效 + TEXT 中文长内容回读")
    void dialectItemsOnH2() throws Exception {
        try (var conn = data.dataSource().getConnection(); var st = conn.createStatement()) {
            // DEFAULT 实证：省略 required/sort_index/rev，取 DDL 默认值
            st.execute("INSERT INTO learn_lesson (id, chapter_id, course_id, title, kind) VALUES ('l-d', 'ch-d', 'c-d', '默认值课时', 'video')");
            try (var rs = st.executeQuery("SELECT required, sort_index, rev FROM learn_lesson WHERE id = 'l-d'")) {
                rs.next();
                assertEquals(1, rs.getInt(1), "required TINYINT DEFAULT 1");
                assertEquals(0, rs.getInt(2), "sort_index DEFAULT 0");
                assertEquals(0, rs.getInt(3), "rev DEFAULT 0");
            }
            st.execute("INSERT INTO learn_lesson_resource (id, lesson_id, resource_domain, resource_ref) VALUES ('r-d', 'l-d', 'external', 'https://example.com/item')");
            try (var rs = st.executeQuery("SELECT resource_role FROM learn_lesson_resource WHERE id = 'r-d'")) {
                rs.next();
                assertEquals("primary", rs.getString(1), "resource_role DEFAULT 'primary'");
            }
        }
        // TINYINT mapper 回读（0 值）
        Lesson lesson = new Lesson();
        lesson.setId("l-t");
        lesson.setChapterId("ch-d");
        lesson.setCourseId("c-d");
        lesson.setTitle("方言课时");
        lesson.setKind("audio");
        lesson.setSortIndex(0);
        lesson.setRequired(0);
        lesson.setUpdatedAt(LocalDateTime.of(2026, 12, 16, 9, 0));
        lesson.setRev(0);
        data.mapper(LessonMapper.class).insert(lesson);
        assertEquals(Integer.valueOf(0), data.mapper(LessonMapper.class).findById("l-t").getRequired(), "TINYINT 0 回读");

        // TEXT 中文长内容回读
        QuestionMapper questions = data.mapper(QuestionMapper.class);
        Question question = new Question();
        question.setId("q-d");
        question.setExamId("x-d");
        question.setKind("essay");
        question.setStem("长题干内容测试".repeat(100));
        question.setScore(10);
        question.setSortIndex(0);
        question.setUpdatedAt(LocalDateTime.of(2026, 12, 16, 9, 0));
        question.setRev(0);
        questions.insert(question);
        assertEquals("长题干内容测试".repeat(100), questions.findById("q-d").getStem(), "TEXT 长内容回读");
    }
}


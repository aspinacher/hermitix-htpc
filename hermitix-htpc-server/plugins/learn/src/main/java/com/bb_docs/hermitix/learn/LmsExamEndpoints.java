package com.bb_docs.hermitix.learn;

import com.bb_docs.hermitix.learn.mapper.AttemptMapper;
import com.bb_docs.hermitix.learn.mapper.ExamMapper;
import com.bb_docs.hermitix.learn.mapper.QuestionMapper;
import com.bb_docs.hermitix.learn.model.Attempt;
import com.bb_docs.hermitix.learn.model.Course;
import com.bb_docs.hermitix.learn.model.Exam;
import com.bb_docs.hermitix.learn.model.Question;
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
import java.util.UUID;

/** G6 LMS · B3 考试组端点·上（分册1 §3.2 考试组 8 路径族/卷4 L5.1；本类=exam CRUD+question 管理 9 方法路由，
 * attempt/answer/grade 见 LmsAttemptEndpoints）：考试 CRUD + 题目管理 + **脱敏下发**。
 *
 * <p>脱敏（防泄题，卷4b §L5.3/分册1 §3.3）：answer_json/explanation 仅对以下请求者下发——
 * owner、active teacher 成员、或持有本人该考试 attempt.status ∈ {submitted,graded,expired} 的考生；
 * 其余（含 in_progress 考生与未开始考生）=null 脱敏。客户端缓存不渲染双保险（卷4b）。</p>
 *
 * <p>纪律（B3 任务书）：信封 json() 只写 data；G16 归属 404 不泄露；PUT rev 乐观锁（exam/question=结构实体
 * requireRev）；分页 limit/offset；camelCase；时间 RFC3339 带时区（G12）。考试无 status 列（V5 DDL）——
 * 可用性=open_at/close_at 时间窗（端点层校验在 LmsAttemptEndpoints）；课程级 publish/archive 属 B2。</p>
 *
 * <p>路由顺序纪律：新路径全部位于 /api/learn/{exams,questions}/**，与既有路由族零交叠（回归=LearnRouteOrderTest）。</p> */
final class LmsExamEndpoints {

    private LmsExamEndpoints() {
    }

    static void register(Router router, LearnEndpoints.Ctx c) {
        Middleware guard = LearnGuard.guard(c.auth());
        // 考试 CRUD
        router.get("/api/learn/exams", guard, e -> listExams(e, c));
        router.post("/api/learn/exams", guard, e -> createExam(e, c));
        router.get("/api/learn/exams/{id}", guard, e -> getExam(e, c));
        router.put("/api/learn/exams/{id}", guard, e -> updateExam(e, c));
        router.delete("/api/learn/exams/{id}", guard, e -> deleteExam(e, c));
        // 题目管理（GET 脱敏同卷4：未 graded 不下发答案）
        router.get("/api/learn/exams/{id}/questions", guard, e -> listQuestions(e, c));
        router.post("/api/learn/exams/{id}/questions", guard, e -> createQuestion(e, c));
        router.put("/api/learn/questions/{id}", guard, e -> updateQuestion(e, c));
        router.delete("/api/learn/questions/{id}", guard, e -> deleteQuestion(e, c));
    }

    // ---------- 考试列表/创建 ----------

    /** 列表：courseId 给定=该课程（可见性校验）；缺省=owner ∪ 成员课程全集（B2 listCourses 同口径）。 */
    private static void listExams(HttpExchange e, LearnEndpoints.Ctx c) {
        String userId = LearnGuard.userIdOf(e, c.auth());
        LmsSupport.Page page = LmsSupport.parsePage(e);
        String courseId = e.request().queryParams().get("courseId");
        List<Exam> rows;
        if (courseId != null && !courseId.isBlank()) {
            LmsSupport.requireVisibleCourse(c, userId, courseId.trim());
            rows = aliveExams(c.data().mapper(ExamMapper.class).listByCourseId(courseId.trim()));
        } else {
            rows = new ArrayList<>();
            for (Course course : LmsAssignmentEndpoints.visibleCourses(c, userId)) {
                rows.addAll(aliveExams(c.data().mapper(ExamMapper.class).listByCourseId(course.getId())));
            }
        }
        e.response().json(200, LmsSupport.pageOf(rows.stream().map(LmsExamEndpoints::examView).toList(), page));
    }

    /** 创建（owner/teacher）：courseId/title 必填；时间窗/分值/次数可选（窗口与 pass_score 校验见 validateExam）。 */
    private static void createExam(HttpExchange e, LearnEndpoints.Ctx c) {
        String userId = LearnGuard.userIdOf(e, c.auth());
        JsonNode body = LearnHttpSupport.jsonBody(e);
        String courseId = body.path("courseId").asText(null);
        LearnHttpSupport.requireNonBlank(courseId, "courseId");
        String title = body.path("title").asText(null);
        LearnHttpSupport.requireNonBlank(title, "title");
        LmsSupport.requireAuthorizableCourse(c, userId, courseId.trim());
        Exam exam = new Exam();
        exam.setId(UUID.randomUUID().toString());
        exam.setCourseId(courseId.trim());
        exam.setTitle(title.trim());
        exam.setDescription(LmsSupport.optionalText(body, "description"));
        exam.setDurationMinutes(LmsSupport.optionalNonNegativeInt(body, "durationMinutes"));
        exam.setMaxScore(LmsSupport.optionalNonNegativeInt(body, "maxScore"));
        exam.setPassScore(LmsSupport.optionalNonNegativeInt(body, "passScore"));
        Integer attemptsAllowed = LmsSupport.optionalNonNegativeInt(body, "attemptsAllowed");
        exam.setAttemptsAllowed(attemptsAllowed == null ? 1 : attemptsAllowed);
        exam.setOpenAt(LmsSupport.parseRfc3339(body, "openAt"));
        exam.setCloseAt(LmsSupport.parseRfc3339(body, "closeAt"));
        exam.setShuffleQuestions(LmsAssignmentEndpoints.optionalFlag(body, "shuffleQuestions", 0));
        validateExam(exam);
        LocalDateTime now = LocalDateTime.now();
        exam.setUpdatedAt(now);
        exam.setRev(0);
        exam.setDeletedAt(null);
        c.data().mapper(ExamMapper.class).insert(exam);
        e.response().json(200, examView(exam));
    }

    // ---------- 考试详情/更新/删除 ----------

    /** 详情（可见性=canReadCourse；卷4：GET 按状态过滤 answer_json）：examView + questions（按请求者脱敏）。 */
    private static void getExam(HttpExchange e, LearnEndpoints.Ctx c) {
        String userId = LearnGuard.userIdOf(e, c.auth());
        String id = e.request().pathVar("id");
        LearnHttpSupport.requireNonBlank(id, "exam id");
        Exam exam = requireExam(c, id);
        LmsSupport.requireVisibleCourse(c, userId, exam.getCourseId());
        boolean includeAnswers = canSeeAnswers(c, userId, exam);
        Map<String, Object> out = new LinkedHashMap<>(examView(exam));
        List<Map<String, Object>> questions = new ArrayList<>();
        for (Question question : aliveQuestions(c.data().mapper(QuestionMapper.class).listByExamId(id))) {
            questions.add(questionView(question, includeAnswers));
        }
        out.put("questions", questions);
        e.response().json(200, out);
    }

    /** 部分更新（owner/teacher）：rev 乐观锁必填；窗口/分值合并后复验。 */
    private static void updateExam(HttpExchange e, LearnEndpoints.Ctx c) {
        String userId = LearnGuard.userIdOf(e, c.auth());
        String id = e.request().pathVar("id");
        LearnHttpSupport.requireNonBlank(id, "exam id");
        Exam exam = requireExam(c, id);
        LmsSupport.requireAuthorizableCourse(c, userId, exam.getCourseId());
        JsonNode body = LearnHttpSupport.jsonBody(e);
        int newRev = LmsSupport.requireRev(body, exam.getRev());
        if (body.has("title")) {
            String newTitle = body.get("title").isTextual() ? body.get("title").asText() : null;
            LearnHttpSupport.requireNonBlank(newTitle, "title");
            exam.setTitle(newTitle.trim());
        }
        if (body.has("description")) {
            exam.setDescription(LmsSupport.optionalText(body, "description"));
        }
        if (body.has("durationMinutes")) {
            exam.setDurationMinutes(LmsSupport.optionalNonNegativeInt(body, "durationMinutes"));
        }
        if (body.has("maxScore")) {
            exam.setMaxScore(LmsSupport.optionalNonNegativeInt(body, "maxScore"));
        }
        if (body.has("passScore")) {
            exam.setPassScore(LmsSupport.optionalNonNegativeInt(body, "passScore"));
        }
        if (body.has("attemptsAllowed")) {
            Integer attempts = LmsSupport.optionalNonNegativeInt(body, "attemptsAllowed");
            exam.setAttemptsAllowed(attempts == null ? exam.getAttemptsAllowed() : attempts);
        }
        if (body.has("openAt")) {
            exam.setOpenAt(LmsSupport.parseRfc3339(body, "openAt"));
        }
        if (body.has("closeAt")) {
            exam.setCloseAt(LmsSupport.parseRfc3339(body, "closeAt"));
        }
        if (body.has("shuffleQuestions")) {
            exam.setShuffleQuestions(LmsAssignmentEndpoints.optionalFlag(body, "shuffleQuestions",
                    exam.getShuffleQuestions() == null ? 0 : exam.getShuffleQuestions()));
        }
        validateExam(exam);
        exam.setRev(newRev);
        exam.setUpdatedAt(LocalDateTime.now());
        c.data().mapper(ExamMapper.class).update(exam);
        e.response().json(200, examView(exam));
    }

    /** 软删（deleted_at）：行保留；非属主 404。 */
    private static void deleteExam(HttpExchange e, LearnEndpoints.Ctx c) {
        String userId = LearnGuard.userIdOf(e, c.auth());
        String id = e.request().pathVar("id");
        LearnHttpSupport.requireNonBlank(id, "exam id");
        Exam exam = requireExam(c, id);
        LmsSupport.requireAuthorizableCourse(c, userId, exam.getCourseId());
        LocalDateTime now = LocalDateTime.now();
        exam.setDeletedAt(now);
        exam.setRev(exam.getRev() + 1);
        exam.setUpdatedAt(now);
        c.data().mapper(ExamMapper.class).update(exam);
        e.response().noContent();
    }

    // ---------- 题目管理 ----------

    /** 题目列表（脱敏同详情口径；分页；sort_index 定序由 mapper 保证）。 */
    private static void listQuestions(HttpExchange e, LearnEndpoints.Ctx c) {
        String userId = LearnGuard.userIdOf(e, c.auth());
        String examId = e.request().pathVar("id");
        LearnHttpSupport.requireNonBlank(examId, "exam id");
        Exam exam = requireExam(c, examId);
        LmsSupport.requireVisibleCourse(c, userId, exam.getCourseId());
        boolean includeAnswers = canSeeAnswers(c, userId, exam);
        LmsSupport.Page page = LmsSupport.parsePage(e);
        e.response().json(200, LmsSupport.pageOf(aliveQuestions(c.data().mapper(QuestionMapper.class).listByExamId(examId))
                .stream().map(x -> questionView(x, includeAnswers)).toList(), page));
    }

    /** 创建题目（owner/teacher）：kind 六值/stem 必填；客观题（选择/判断/填空）必带 answerJson，
     * 选择题必带 optionsJson（自动评分与作答前置，422）。 */
    private static void createQuestion(HttpExchange e, LearnEndpoints.Ctx c) {
        String userId = LearnGuard.userIdOf(e, c.auth());
        String examId = e.request().pathVar("id");
        LearnHttpSupport.requireNonBlank(examId, "exam id");
        Exam exam = requireExam(c, examId);
        LmsSupport.requireAuthorizableCourse(c, userId, exam.getCourseId());
        JsonNode body = LearnHttpSupport.jsonBody(e);
        String kind = LmsSupport.requireEnum(body, "kind", LmsSupport.QUESTION_KIND);
        String stem = body.path("stem").asText(null);
        LearnHttpSupport.requireNonBlank(stem, "stem");
        String optionsJson = LmsSupport.optionalJsonText(body, "optionsJson");
        String answerJson = LmsSupport.optionalJsonText(body, "answerJson");
        validateQuestionShape(kind, optionsJson, answerJson);
        Integer score = LmsSupport.optionalNonNegativeInt(body, "score");
        Question question = new Question();
        question.setId(UUID.randomUUID().toString());
        question.setExamId(examId);
        question.setKind(kind);
        question.setStem(stem.trim());
        question.setOptionsJson(optionsJson);
        question.setAnswerJson(answerJson);
        question.setScore(score == null ? 1 : score);
        Integer sortIndex = LmsSupport.optionalNonNegativeInt(body, "sortIndex");
        question.setSortIndex(sortIndex != null ? sortIndex
                : aliveQuestions(c.data().mapper(QuestionMapper.class).listByExamId(examId)).stream()
                        .mapToInt(Question::getSortIndex).max().orElse(-1) + 1);
        question.setExplanation(LmsSupport.optionalText(body, "explanation"));
        LocalDateTime now = LocalDateTime.now();
        question.setUpdatedAt(now);
        question.setRev(0);
        question.setDeletedAt(null);
        c.data().mapper(QuestionMapper.class).insert(question);
        e.response().json(200, questionView(question, true));
    }

    /** 部分更新（owner/teacher）：rev 乐观锁必填；kind/载荷合并后复验客观题答案与选项要求。 */
    private static void updateQuestion(HttpExchange e, LearnEndpoints.Ctx c) {
        String userId = LearnGuard.userIdOf(e, c.auth());
        String id = e.request().pathVar("id");
        LearnHttpSupport.requireNonBlank(id, "question id");
        Question question = c.data().mapper(QuestionMapper.class).findById(id);
        if (question == null || question.getDeletedAt() != null) {
            throw new ApiException(ErrorCode.NOT_FOUND, "题目不存在: " + id);
        }
        Exam exam = requireExam(c, question.getExamId());
        LmsSupport.requireAuthorizableCourse(c, userId, exam.getCourseId());
        JsonNode body = LearnHttpSupport.jsonBody(e);
        int newRev = LmsSupport.requireRev(body, question.getRev());
        if (body.has("kind")) {
            question.setKind(LmsSupport.requireEnum(body, "kind", LmsSupport.QUESTION_KIND));
        }
        if (body.has("stem")) {
            String newStem = body.get("stem").isTextual() ? body.get("stem").asText() : null;
            LearnHttpSupport.requireNonBlank(newStem, "stem");
            question.setStem(newStem.trim());
        }
        if (body.has("optionsJson")) {
            question.setOptionsJson(LmsSupport.optionalJsonText(body, "optionsJson"));
        }
        if (body.has("answerJson")) {
            question.setAnswerJson(LmsSupport.optionalJsonText(body, "answerJson"));
        }
        if (body.has("score")) {
            Integer score = LmsSupport.optionalNonNegativeInt(body, "score");
            question.setScore(score == null ? question.getScore() : score);
        }
        if (body.has("sortIndex")) {
            Integer sortIndex = LmsSupport.optionalNonNegativeInt(body, "sortIndex");
            question.setSortIndex(sortIndex == null ? question.getSortIndex() : sortIndex);
        }
        if (body.has("explanation")) {
            question.setExplanation(LmsSupport.optionalText(body, "explanation"));
        }
        validateQuestionShape(question.getKind(), question.getOptionsJson(), question.getAnswerJson());
        question.setRev(newRev);
        question.setUpdatedAt(LocalDateTime.now());
        c.data().mapper(QuestionMapper.class).update(question);
        e.response().json(200, questionView(question, true));
    }

    /** 软删（deleted_at）：行保留；非属主 404。 */
    private static void deleteQuestion(HttpExchange e, LearnEndpoints.Ctx c) {
        String userId = LearnGuard.userIdOf(e, c.auth());
        String id = e.request().pathVar("id");
        LearnHttpSupport.requireNonBlank(id, "question id");
        Question question = c.data().mapper(QuestionMapper.class).findById(id);
        if (question == null || question.getDeletedAt() != null) {
            throw new ApiException(ErrorCode.NOT_FOUND, "题目不存在: " + id);
        }
        Exam exam = requireExam(c, question.getExamId());
        LmsSupport.requireAuthorizableCourse(c, userId, exam.getCourseId());
        LocalDateTime now = LocalDateTime.now();
        question.setDeletedAt(now);
        question.setRev(question.getRev() + 1);
        question.setUpdatedAt(now);
        c.data().mapper(QuestionMapper.class).update(question);
        e.response().noContent();
    }

    // ---------- 脱敏（防泄题，卷4b §L5.3） ----------

    /** 答案可见性：owner/active teacher 全量；考生仅当本人存在 status ∈ {submitted,graded,expired} 尝试。
     *  （in_progress 考生与未尝试考生=脱敏；字面落地分册1 §3.3 下发集，多次数场景泄题面见批次回报标注。） */
    static boolean canSeeAnswers(LearnEndpoints.Ctx c, String userId, Exam exam) {
        Course course = LmsSupport.requireCourse(c, exam.getCourseId());
        if (LmsSupport.isAuthorizable(c, userId, course)) {
            return true;
        }
        return c.data().mapper(AttemptMapper.class).listByExamIdAndUserId(exam.getId(), userId).stream()
                .filter(LmsSupport::alive)
                .anyMatch(x -> LmsSupport.ATTEMPT_REVIEWABLE.contains(x.getStatus()));
    }

    /** 题目视图：includeAnswers=false 时 answerJson/explanation 置 null（脱敏下发，键保留值置空）。 */
    static Map<String, Object> questionView(Question question, boolean includeAnswers) {
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("id", question.getId());
        out.put("examId", question.getExamId());
        out.put("kind", question.getKind());
        out.put("stem", question.getStem());
        out.put("optionsJson", question.getOptionsJson());
        out.put("answerJson", includeAnswers ? question.getAnswerJson() : null);
        out.put("score", question.getScore());
        out.put("sortIndex", question.getSortIndex());
        out.put("explanation", includeAnswers ? question.getExplanation() : null);
        out.put("updatedAt", LmsSupport.rfc3339(question.getUpdatedAt()));
        out.put("rev", question.getRev());
        return out;
    }

    // ---------- 校验/工具 ----------

    /** 考试字段校验：窗口 close_at > open_at（双有）；pass_score ≤ max_score（双有）。 */
    private static void validateExam(Exam exam) {
        if (exam.getOpenAt() != null && exam.getCloseAt() != null && !exam.getCloseAt().isAfter(exam.getOpenAt())) {
            throw new ApiException(ErrorCode.VALIDATION, "closeAt 必须晚于 openAt");
        }
        if (exam.getPassScore() != null && exam.getMaxScore() != null && exam.getPassScore() > exam.getMaxScore()) {
            throw new ApiException(ErrorCode.VALIDATION, "passScore 不得超过 maxScore=" + exam.getMaxScore());
        }
    }

    /** 题目形状校验：客观题必带 answerJson；单选题必带 optionsJson（自动评分前置，422）。 */
    private static void validateQuestionShape(String kind, String optionsJson, String answerJson) {
        boolean objective = LmsGrading.isObjective(kind);
        if (objective && (answerJson == null || answerJson.isBlank())) {
            throw new ApiException(ErrorCode.VALIDATION, "客观题（" + kind + "）必须携带 answerJson（自动评分前置）");
        }
        boolean choice = "single_choice".equals(kind) || "multi_choice".equals(kind);
        if (choice && (optionsJson == null || optionsJson.isBlank())) {
            throw new ApiException(ErrorCode.VALIDATION, "选择题（" + kind + "）必须携带 optionsJson");
        }
    }

    static Exam requireExam(LearnEndpoints.Ctx c, String id) {
        Exam exam = c.data().mapper(ExamMapper.class).findById(id);
        if (exam == null || exam.getDeletedAt() != null) {
            throw new ApiException(ErrorCode.NOT_FOUND, "考试不存在: " + id);
        }
        return exam;
    }

    private static List<Exam> aliveExams(List<Exam> rows) {
        return rows.stream().filter(LmsSupport::alive).toList();
    }

    private static List<Question> aliveQuestions(List<Question> rows) {
        return rows.stream().filter(LmsSupport::alive).toList();
    }

    // ---------- 实体视图 ----------

    static Map<String, Object> examView(Exam exam) {
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("id", exam.getId());
        out.put("courseId", exam.getCourseId());
        out.put("title", exam.getTitle());
        out.put("description", exam.getDescription());
        out.put("durationMinutes", exam.getDurationMinutes());
        out.put("maxScore", exam.getMaxScore());
        out.put("passScore", exam.getPassScore());
        out.put("attemptsAllowed", exam.getAttemptsAllowed());
        out.put("openAt", LmsSupport.rfc3339(exam.getOpenAt()));
        out.put("closeAt", LmsSupport.rfc3339(exam.getCloseAt()));
        out.put("shuffleQuestions", exam.getShuffleQuestions());
        out.put("updatedAt", LmsSupport.rfc3339(exam.getUpdatedAt()));
        out.put("rev", exam.getRev());
        return out;
    }
}

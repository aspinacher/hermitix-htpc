package com.bb_docs.hermitix.learn;

import com.bb_docs.hermitix.learn.mapper.AnswerMapper;
import com.bb_docs.hermitix.learn.mapper.AttemptMapper;
import com.bb_docs.hermitix.learn.mapper.EnrollmentMapper;
import com.bb_docs.hermitix.learn.mapper.ExamMapper;
import com.bb_docs.hermitix.learn.mapper.QuestionMapper;
import com.bb_docs.hermitix.learn.model.Answer;
import com.bb_docs.hermitix.learn.model.Attempt;
import com.bb_docs.hermitix.learn.model.Course;
import com.bb_docs.hermitix.learn.model.Enrollment;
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
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.UUID;

/** G6 LMS · B3 考试组端点·下（分册1 §3.2 考试组 8 路径族/卷4 L5.1；本类=attempt/answer/grade 7 方法路由，
 * exam/question CRUD 见 LmsExamEndpoints）：尝试开考（次数/时间窗）+ 答卷增量保存（uk 幂等 upsert）
 * + 交卷/过期 + 自动评分（客观题）与教师批改（主观题）。
 *
 * <p>尝试四态机（LRN-08；learn_attempt.status=in_progress/submitted/graded/expired，不跳态）：
 * in_progress →（PUT submitted）submitted →（POST grade 全题判分完毕）graded；in_progress →（PUT expired）expired（终态）。
 * submitted 后答卷只读（LRN-08）；expired 为终态（不可交卷/评分）。考试无 status 列（V5 DDL）——
 * 可用性=open_at/close_at 时间窗：开考校验 open_at/close_at/attempts_allowed（409）；close_at 后答卷写入截止
 * （服务端 close_at 优先=双时钟仲裁服务端侧落地，客户端宽容未决见索引 §7.2⑧，批次回报标注）。</p>
 *
 * <p>自动评分（LmsGrading，一致率 100% 金样题库回归）：客观题四值按归一化比对自动判分（graded_by=system）；
 * 未作答客观题记 0 分不落行；主观题 short_answer/essay 留人工（教师 scores 入参批改，非教师携带 scores=422）；
 * 全题判分完毕 → attempt.status=graded + score=总分；存在待批改主观题 → 维持 submitted + pending 清单；
 * 重评幂等（同输入同结果，未变化行不重复写）。</p>
 *
 * <p>纪律（B3 任务书）：信封 json() 只写 data；G16——非本人/非教师/不存在一律 404；分页 limit/offset；
 * camelCase；时间 RFC3339（G12）。路由顺序纪律：新路径全部位于 /api/learn/{exams/{id}/attempts,attempts}/**，
 * 与既有路由族零交叠（回归=LearnRouteOrderTest）。</p> */
final class LmsAttemptEndpoints {

    private LmsAttemptEndpoints() {
    }

    static void register(Router router, LearnEndpoints.Ctx c) {
        Middleware guard = LearnGuard.guard(c.auth());
        // 尝试（uk(exam_id,user_id,attempt_no)）
        router.get("/api/learn/exams/{id}/attempts", guard, e -> listAttempts(e, c));
        router.post("/api/learn/exams/{id}/attempts", guard, e -> startAttempt(e, c));
        router.get("/api/learn/attempts/{id}", guard, e -> getAttempt(e, c));
        router.put("/api/learn/attempts/{id}", guard, e -> updateAttempt(e, c));
        // 答卷（uk(attempt_id,question_id) 幂等 upsert；submitted 后只读）
        router.get("/api/learn/attempts/{id}/answers", guard, e -> listAnswers(e, c));
        router.put("/api/learn/attempts/{id}/answers", guard, e -> saveAnswers(e, c));
        // 评分（客观题自动 + 主观题教师）
        router.post("/api/learn/attempts/{id}/grade", guard, e -> gradeAttempt(e, c));
    }

    // ---------- 尝试列表/开考 ----------

    /** 尝试列表：owner/teacher=全考试（B1 mapper 仅按 user 查询——教师视角经报名名单聚合，N+1 在家庭量级可接受）；
     * 其他=仅本人（未报名者列表为空，无泄露面）。 */
    private static void listAttempts(HttpExchange e, LearnEndpoints.Ctx c) {
        String userId = LearnGuard.userIdOf(e, c.auth());
        String examId = e.request().pathVar("id");
        LearnHttpSupport.requireNonBlank(examId, "exam id");
        Exam exam = LmsExamEndpoints.requireExam(c, examId);
        Course course = LmsSupport.requireCourse(c, exam.getCourseId());
        AttemptMapper attempts = c.data().mapper(AttemptMapper.class);
        List<Attempt> rows;
        if (LmsSupport.isAuthorizable(c, userId, course)) {
            List<String> userIds = new ArrayList<>();
            userIds.add(userId);
            for (Enrollment enrollment : c.data().mapper(EnrollmentMapper.class).listByCourseId(exam.getCourseId())) {
                if (LmsSupport.alive(enrollment) && !userIds.contains(enrollment.getUserId())) {
                    userIds.add(enrollment.getUserId());
                }
            }
            rows = new ArrayList<>();
            for (String candidate : userIds) {
                for (Attempt attempt : attempts.listByExamIdAndUserId(examId, candidate)) {
                    if (rows.stream().noneMatch(x -> x.getId().equals(attempt.getId()))) {
                        rows.add(attempt);
                    }
                }
            }
        } else {
            rows = attempts.listByExamIdAndUserId(examId, userId);
        }
        LmsSupport.Page page = LmsSupport.parsePage(e);
        e.response().json(200, LmsSupport.pageOf(aliveAttempts(rows).stream()
                .map(LmsAttemptEndpoints::attemptView).toList(), page));
    }

    /** 开考（uk 含 attempt_no）：报名有效或 owner/teacher；open_at 前/close_at 后/次数用尽 → 409；
     * attempt_no=现存最大+1（含软删行防 uk 撞号）。 */
    private static void startAttempt(HttpExchange e, LearnEndpoints.Ctx c) {
        String userId = LearnGuard.userIdOf(e, c.auth());
        String examId = e.request().pathVar("id");
        LearnHttpSupport.requireNonBlank(examId, "exam id");
        Exam exam = LmsExamEndpoints.requireExam(c, examId);
        Course course = LmsSupport.requireCourse(c, exam.getCourseId());
        if (!LmsSupport.isAuthorizable(c, userId, course)) {
            LmsSupport.requireActiveEnrollment(c, exam.getCourseId(), userId);
        }
        LocalDateTime now = LocalDateTime.now();
        if (exam.getOpenAt() != null && now.isBefore(exam.getOpenAt())) {
            throw new ApiException(ErrorCode.CONFLICT, "考试未开始");
        }
        if (exam.getCloseAt() != null && now.isAfter(exam.getCloseAt())) {
            throw new ApiException(ErrorCode.CONFLICT, "考试已结束");
        }
        List<Attempt> existing = aliveAttempts(c.data().mapper(AttemptMapper.class).listByExamIdAndUserId(examId, userId));
        int attemptsAllowed = exam.getAttemptsAllowed() == null ? 1 : exam.getAttemptsAllowed();
        if (existing.size() >= attemptsAllowed) {
            throw new ApiException(ErrorCode.CONFLICT, "尝试次数已用尽（attemptsAllowed=" + attemptsAllowed + "）");
        }
        int allRowsMax = c.data().mapper(AttemptMapper.class).listByExamIdAndUserId(examId, userId).stream()
                .mapToInt(Attempt::getAttemptNo).max().orElse(0);
        Attempt attempt = new Attempt();
        attempt.setId(UUID.randomUUID().toString());
        attempt.setExamId(examId);
        attempt.setUserId(userId);
        attempt.setAttemptNo(allRowsMax + 1);
        attempt.setStatus("in_progress");
        attempt.setStartedAt(now);
        attempt.setSubmittedAt(null);
        attempt.setDurationUsedSec(null);
        attempt.setScore(null);
        attempt.setUpdatedAt(now);
        attempt.setRev(0);
        attempt.setDeletedAt(null);
        c.data().mapper(AttemptMapper.class).insert(attempt);
        e.response().json(200, attemptView(attempt));
    }

    // ---------- 尝试详情/交卷/过期 ----------

    /** 详情：本人或 owner/teacher（其余 404）。 */
    private static void getAttempt(HttpExchange e, LearnEndpoints.Ctx c) {
        String userId = LearnGuard.userIdOf(e, c.auth());
        String id = e.request().pathVar("id");
        LearnHttpSupport.requireNonBlank(id, "attempt id");
        Attempt attempt = requireAttempt(c, id);
        requireAttemptAccess(c, userId, attempt);
        e.response().json(200, attemptView(attempt));
    }

    /** 交卷/过期（仅本人）：{status: submitted|expired, durationUsedSec?}；仅 in_progress 可迁移（锁定后 409）。
     * submitted=锁定快照（submitted_at 留痕；close_at 后补交=断网/到点强制提交语义，答卷已在 close_at 截止）；
     * expired=终态（放弃/窗口结束未交）。 */
    private static void updateAttempt(HttpExchange e, LearnEndpoints.Ctx c) {
        String userId = LearnGuard.userIdOf(e, c.auth());
        String id = e.request().pathVar("id");
        LearnHttpSupport.requireNonBlank(id, "attempt id");
        Attempt attempt = requireAttempt(c, id);
        if (!userId.equals(attempt.getUserId())) {
            throw new ApiException(ErrorCode.NOT_FOUND, "尝试不存在: " + id);
        }
        JsonNode body = LearnHttpSupport.jsonBody(e);
        String status = LmsSupport.requireEnum(body, "status", Set.of("submitted", "expired"));
        int newRev = LmsSupport.optionalRev(body, attempt.getRev());
        String current = attempt.getStatus();
        if (!"in_progress".equals(current)) {
            throw new ApiException(ErrorCode.CONFLICT, switch (current) {
                case "submitted" -> "尝试已提交，答卷已锁定";
                case "graded" -> "尝试已评分";
                default -> "尝试已过期";
            });
        }
        if (body.has("durationUsedSec")) {
            Integer duration = LmsSupport.optionalNonNegativeInt(body, "durationUsedSec");
            attempt.setDurationUsedSec(duration != null ? duration : attempt.getDurationUsedSec());
        }
        if ("submitted".equals(status)) {
            attempt.setSubmittedAt(LocalDateTime.now());
        }
        attempt.setStatus(status);
        attempt.setRev(newRev);
        attempt.setUpdatedAt(LocalDateTime.now());
        c.data().mapper(AttemptMapper.class).update(attempt);
        e.response().json(200, attemptView(attempt));
    }

    // ---------- 答卷 ----------

    /** 答卷列表：本人或 owner/teacher（其余 404）；分页。 */
    private static void listAnswers(HttpExchange e, LearnEndpoints.Ctx c) {
        String userId = LearnGuard.userIdOf(e, c.auth());
        String id = e.request().pathVar("id");
        LearnHttpSupport.requireNonBlank(id, "attempt id");
        Attempt attempt = requireAttempt(c, id);
        requireAttemptAccess(c, userId, attempt);
        LmsSupport.Page page = LmsSupport.parsePage(e);
        e.response().json(200, LmsSupport.pageOf(aliveAnswers(c.data().mapper(AnswerMapper.class).listByAttemptId(id))
                .stream().map(LmsAttemptEndpoints::answerView).toList(), page));
    }

    /** 答卷增量保存（仅本人）：{answers:[{questionId, responseJson}]}；uk(attempt_id,question_id) 幂等 upsert。
     * 仅 in_progress 可写（submitted/graded=只读 409；expired=终态 409）；close_at 后写入截止（服务端优先）；
     * 题目须属本考试（跨考试 404 G16 同形）；responseJson 显式 null=清空该题作答。 */
    private static void saveAnswers(HttpExchange e, LearnEndpoints.Ctx c) {
        String userId = LearnGuard.userIdOf(e, c.auth());
        String id = e.request().pathVar("id");
        LearnHttpSupport.requireNonBlank(id, "attempt id");
        Attempt attempt = requireAttempt(c, id);
        if (!userId.equals(attempt.getUserId())) {
            throw new ApiException(ErrorCode.NOT_FOUND, "尝试不存在: " + id);
        }
        String status = attempt.getStatus();
        if (!"in_progress".equals(status)) {
            throw new ApiException(ErrorCode.CONFLICT, switch (status) {
                case "submitted", "graded" -> "尝试已提交，答卷只读";
                default -> "尝试已过期，答卷只读";
            });
        }
        Exam exam = LmsExamEndpoints.requireExam(c, attempt.getExamId());
        LocalDateTime now = LocalDateTime.now();
        if (exam.getCloseAt() != null && now.isAfter(exam.getCloseAt())) {
            throw new ApiException(ErrorCode.CONFLICT, "已过 closeAt，答卷已锁定");
        }
        JsonNode body = LearnHttpSupport.jsonBody(e);
        JsonNode answersNode = body.path("answers");
        if (!answersNode.isArray()) {
            throw new ApiException(ErrorCode.BAD_REQUEST, "answers 须为数组（增量保存）");
        }
        AnswerMapper answerMapper = c.data().mapper(AnswerMapper.class);
        List<Map<String, Object>> saved = new ArrayList<>();
        for (JsonNode item : answersNode) {
            String questionId = item.path("questionId").asText(null);
            LearnHttpSupport.requireNonBlank(questionId, "questionId");
            if (item.path("responseJson").isMissingNode()) {
                throw new ApiException(ErrorCode.BAD_REQUEST, "答卷项缺少 responseJson（显式 null=清空）");
            }
            String responseJson = LmsSupport.optionalJsonText(item, "responseJson");
            Question question = c.data().mapper(QuestionMapper.class).findById(questionId.trim());
            if (question == null || question.getDeletedAt() != null || !attempt.getExamId().equals(question.getExamId())) {
                throw new ApiException(ErrorCode.NOT_FOUND, "题目不存在: " + questionId);
            }
            Answer existing = answerMapper.findByAttemptAndQuestion(id, question.getId());
            Answer answer = new Answer();
            answer.setId(existing != null ? existing.getId() : UUID.randomUUID().toString());
            answer.setAttemptId(id);
            answer.setQuestionId(question.getId());
            answer.setResponseJson(responseJson);
            answer.setAwardedScore(null);
            answer.setGradedBy(null);
            answer.setGradedAt(null);
            answer.setUpdatedAt(now);
            answer.setRev(existing != null ? existing.getRev() + 1 : 0);
            answer.setDeletedAt(null);
            answerMapper.upsert(answer);
            saved.add(answerView(answer));
        }
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("saved", saved.size());
        out.put("items", saved);
        e.response().json(200, out);
    }

    // ---------- 评分 ----------

    /** 评分（本人或 owner/teacher；仅 submitted/graded 可评——in_progress 未交卷/expired 终态 409）：
     * 客观题自动判分（LmsGrading，graded_by=system，未作答客观题记 0 不落行）+ 主观题教师批改
     * （scores={questionId: score} 入参，0..题分值越界 422；非教师携带 scores=422）；
     * 全题判分完毕 → graded + score=总分；存在待批改主观题 → 维持 submitted + pendingSubjective 清单；
     * 重评幂等（同输入同结果，未变化行不重复写）。 */
    private static void gradeAttempt(HttpExchange e, LearnEndpoints.Ctx c) {
        String userId = LearnGuard.userIdOf(e, c.auth());
        String id = e.request().pathVar("id");
        LearnHttpSupport.requireNonBlank(id, "attempt id");
        Attempt attempt = requireAttempt(c, id);
        requireAttemptAccess(c, userId, attempt);
        String status = attempt.getStatus();
        if ("in_progress".equals(status)) {
            throw new ApiException(ErrorCode.CONFLICT, "未提交的尝试不可评分");
        }
        if ("expired".equals(status)) {
            throw new ApiException(ErrorCode.CONFLICT, "已过期的尝试不可评分");
        }
        Exam exam = LmsExamEndpoints.requireExam(c, attempt.getExamId());
        JsonNode body = LearnHttpSupport.jsonBody(e);
        Map<String, Integer> teacherScores = parseTeacherScores(c, userId, exam, body);

        List<Question> questions = aliveQuestions(c.data().mapper(QuestionMapper.class).listByExamId(exam.getId()));
        Map<String, Answer> answerByQuestion = new LinkedHashMap<>();
        for (Answer answer : aliveAnswers(c.data().mapper(AnswerMapper.class).listByAttemptId(id))) {
            answerByQuestion.put(answer.getQuestionId(), answer);
        }
        AnswerMapper answerMapper = c.data().mapper(AnswerMapper.class);
        LocalDateTime now = LocalDateTime.now();
        int autoGraded = 0;
        Set<String> pendingSubjective = new LinkedHashSet<>();
        int total = 0;

        for (Question question : questions) {
            Answer answer = answerByQuestion.get(question.getId());
            if (LmsGrading.isObjective(question.getKind())) {
                int awarded = answer != null
                        && LmsGrading.objectiveMatches(question.getKind(), answer.getResponseJson(), question.getAnswerJson())
                        ? question.getScore()
                        : 0;
                if (answer != null) {
                    // 幂等：已按同结果评过（system）则不重复写（rev 稳定）
                    boolean unchanged = awarded == (answer.getAwardedScore() == null ? -1 : answer.getAwardedScore())
                            && "system".equals(answer.getGradedBy());
                    if (!unchanged) {
                        answer.setAwardedScore(awarded);
                        answer.setGradedBy("system");
                        answer.setGradedAt(now);
                        answer.setRev(answer.getRev() + 1);
                        answer.setUpdatedAt(now);
                        answerMapper.update(answer);
                    }
                }
                autoGraded++;
                total += awarded;
                continue;
            }
            // 主观题：教师入参批改；无入参=待批改（pending，不计总分）
            Integer teacher = teacherScores.get(question.getId());
            if (teacher == null) {
                if (answer != null && answer.getAwardedScore() != null) {
                    total += answer.getAwardedScore();
                } else {
                    pendingSubjective.add(question.getId());
                }
                continue;
            }
            if (answer == null) {
                answer = new Answer();
                answer.setId(UUID.randomUUID().toString());
                answer.setAttemptId(id);
                answer.setQuestionId(question.getId());
                answer.setResponseJson(null);
                answer.setRev(0);
                answer.setUpdatedAt(now);
                answer.setDeletedAt(null);
                answer.setAwardedScore(teacher);
                answer.setGradedBy(userId);
                answer.setGradedAt(now);
                answerMapper.insert(answer);
            } else {
                boolean unchanged = teacher == (answer.getAwardedScore() == null ? -2 : answer.getAwardedScore())
                        && userId.equals(answer.getGradedBy());
                if (!unchanged) {
                    answer.setAwardedScore(teacher);
                    answer.setGradedBy(userId);
                    answer.setGradedAt(now);
                    answer.setRev(answer.getRev() + 1);
                    answer.setUpdatedAt(now);
                    answerMapper.update(answer);
                }
            }
            total += teacher;
        }

        boolean complete = pendingSubjective.isEmpty();
        if (complete) {
            attempt.setStatus("graded");
            attempt.setScore(total);
        } else {
            attempt.setScore(null);
        }
        attempt.setRev(LmsSupport.optionalRev(body, attempt.getRev()));
        attempt.setUpdatedAt(now);
        c.data().mapper(AttemptMapper.class).update(attempt);

        Map<String, Object> out = new LinkedHashMap<>();
        out.put("attempt", attemptView(attempt));
        out.put("autoGraded", autoGraded);
        out.put("pendingSubjective", new ArrayList<>(pendingSubjective));
        e.response().json(200, out);
    }

    /** 教师批改入参解析：scores={questionId: score}；非 owner/teacher 携带 → 422；
     * 分值须为整数且 0..题目分值（越界 422）；题目须属本考试（否则 404）。 */
    private static Map<String, Integer> parseTeacherScores(LearnEndpoints.Ctx c, String userId, Exam exam,
                                                           JsonNode body) {
        Map<String, Integer> out = new LinkedHashMap<>();
        JsonNode scoresNode = body.path("scores");
        if (scoresNode.isMissingNode() || scoresNode.isNull()) {
            return out;
        }
        Course course = LmsSupport.requireCourse(c, exam.getCourseId());
        if (!LmsSupport.isAuthorizable(c, userId, course)) {
            throw new ApiException(ErrorCode.VALIDATION, "主观题批改须 teacher 角色（owner/teacher 成员）");
        }
        if (!scoresNode.isObject()) {
            throw new ApiException(ErrorCode.BAD_REQUEST, "scores 须为对象 {questionId: score}");
        }
        Map<String, Question> examQuestions = new LinkedHashMap<>();
        for (Question question : aliveQuestions(c.data().mapper(QuestionMapper.class).listByExamId(exam.getId()))) {
            examQuestions.put(question.getId(), question);
        }
        var fields = scoresNode.fields();
        while (fields.hasNext()) {
            var field = fields.next();
            JsonNode value = field.getValue();
            if (!value.isNumber()) {
                throw new ApiException(ErrorCode.BAD_REQUEST, "scores." + field.getKey() + " 须为整数");
            }
            Question question = examQuestions.get(field.getKey());
            if (question == null) {
                throw new ApiException(ErrorCode.NOT_FOUND, "题目不存在: " + field.getKey());
            }
            int score = value.asInt();
            if (score < 0 || (question.getScore() != null && score > question.getScore())) {
                throw new ApiException(ErrorCode.VALIDATION,
                        "scores." + field.getKey() + " 越界（0.." + question.getScore() + "）: " + score);
            }
            out.put(field.getKey(), score);
        }
        return out;
    }

    // ---------- 归属/工具 ----------

    /** 尝试访问：本人或 owner/teacher（其余 404 G16 同形）。 */
    private static void requireAttemptAccess(LearnEndpoints.Ctx c, String userId, Attempt attempt) {
        if (userId.equals(attempt.getUserId())) {
            return;
        }
        Exam exam = LmsExamEndpoints.requireExam(c, attempt.getExamId());
        Course course = LmsSupport.requireCourse(c, exam.getCourseId());
        if (!LmsSupport.isAuthorizable(c, userId, course)) {
            throw new ApiException(ErrorCode.NOT_FOUND, "尝试不存在: " + attempt.getId());
        }
    }

    private static Attempt requireAttempt(LearnEndpoints.Ctx c, String id) {
        Attempt attempt = c.data().mapper(AttemptMapper.class).findById(id);
        if (attempt == null || attempt.getDeletedAt() != null) {
            throw new ApiException(ErrorCode.NOT_FOUND, "尝试不存在: " + id);
        }
        return attempt;
    }

    private static List<Attempt> aliveAttempts(List<Attempt> rows) {
        return rows.stream().filter(LmsSupport::alive).toList();
    }

    private static List<Question> aliveQuestions(List<Question> rows) {
        return rows.stream().filter(LmsSupport::alive).toList();
    }

    private static List<Answer> aliveAnswers(List<Answer> rows) {
        return rows.stream().filter(LmsSupport::alive).toList();
    }

    // ---------- 实体视图 ----------

    static Map<String, Object> attemptView(Attempt attempt) {
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("id", attempt.getId());
        out.put("examId", attempt.getExamId());
        out.put("userId", attempt.getUserId());
        out.put("attemptNo", attempt.getAttemptNo());
        out.put("status", attempt.getStatus());
        out.put("startedAt", LmsSupport.rfc3339(attempt.getStartedAt()));
        out.put("submittedAt", LmsSupport.rfc3339(attempt.getSubmittedAt()));
        out.put("durationUsedSec", attempt.getDurationUsedSec());
        out.put("score", attempt.getScore());
        out.put("updatedAt", LmsSupport.rfc3339(attempt.getUpdatedAt()));
        out.put("rev", attempt.getRev());
        return out;
    }

    static Map<String, Object> answerView(Answer answer) {
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("id", answer.getId());
        out.put("attemptId", answer.getAttemptId());
        out.put("questionId", answer.getQuestionId());
        out.put("responseJson", answer.getResponseJson());
        out.put("awardedScore", answer.getAwardedScore());
        out.put("gradedBy", answer.getGradedBy());
        out.put("gradedAt", LmsSupport.rfc3339(answer.getGradedAt()));
        out.put("updatedAt", LmsSupport.rfc3339(answer.getUpdatedAt()));
        out.put("rev", answer.getRev());
        return out;
    }
}

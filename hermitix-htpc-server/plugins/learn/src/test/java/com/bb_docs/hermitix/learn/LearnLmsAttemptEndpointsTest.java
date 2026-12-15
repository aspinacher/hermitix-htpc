package com.bb_docs.hermitix.learn;

import com.bb_docs.hermitix.learn.mapper.AnswerMapper;
import com.bb_docs.hermitix.learn.mapper.LearnMappers;
import com.bb_docs.hermitix.learn.mapper.LmsMappers;
import com.bb_docs.hermitix.learn.model.Answer;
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

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

/** G6 LMS · B3 考试组端点·下 H2 实证（分册1 §6 B3 口径）：尝试四态机不跳态+次数/时间窗 409+答卷 uk 幂等 upsert
 * +submitted 锁定+close_at 写入截止+自动评分一致率 100%（金样题库：客观题四值全形态归一化比对）
 * +主观题教师批改+重评幂等+脱敏回归（交卷后答案解锁）。夹具惯例同 LearnLmsAssignmentEndpointsTest。 */
class LearnLmsAttemptEndpointsTest {

    private static final String U1 = "u1";
    private static final String U2 = "u2";
    private static final String U3 = "u3";

    private LearnH2DataAccess data;
    private LearnTestRouter router;
    private String courseId;

    @BeforeEach
    void setUp() throws Exception {
        data = LearnH2DataAccess.start();
        data.migrate(List.of(LearnH2DataAccess.MIGRATION_LOCATION), LearnH2DataAccess.HISTORY_TABLE);
        data.registerMappers(LearnMappers.all());
        data.registerMappers(LmsMappers.all());
        router = new LearnTestRouter();
        LearnEndpoints.Ctx ctx = new LearnEndpoints.Ctx(data, new LearnTestAuthService(), null);
        LearnDeckShareEndpoints.register(router, ctx);
        LearnDeckTransferEndpoints.register(router, ctx);
        LmsCourseEndpoints.register(router, ctx);
        LmsEnrollmentEndpoints.register(router, ctx);
        LmsAssignmentEndpoints.register(router, ctx);
        LmsExamEndpoints.register(router, ctx);
        LmsAttemptEndpoints.register(router, ctx);
        LmsMemberEndpoints.register(router, ctx);
        LearnEndpoints.register(router, ctx);
        courseId = createCourse(U1, "尝试课程", "family");
    }

    @AfterEach
    void tearDown() {
        if (data != null) {
            data.close();
        }
    }

    // ---------- 开考 ----------

    @Test
    @DisplayName("开考：未报名 404；open_at 前/close_at 后/次数用尽 409；attempt_no 自增；owner 免报名")
    @SuppressWarnings("unchecked")
    void attemptStartValidation() throws Exception {
        String openExam = createExam(U1, "开放考试", null, null, 1);
        expectFailure(ErrorCode.NOT_FOUND, "POST", "/api/learn/exams/{id}/attempts", null, Map.of("id", openExam), null, U2);
        enroll(U2, courseId);
        HttpExchange first = call("POST", "/api/learn/exams/{id}/attempts", null, Map.of("id", openExam), null, U2);
        assertEquals(200, ((LearnTestExchange.CapturedResponse) first.response()).status());
        Map<String, Object> firstBody = (Map<String, Object>) ((LearnTestExchange.CapturedResponse) first.response()).body();
        assertEquals(1, firstBody.get("attemptNo"));
        assertEquals("in_progress", firstBody.get("status"));

        // 次数用尽（attemptsAllowed=1）→ 409
        expectFailure(ErrorCode.CONFLICT, "POST", "/api/learn/exams/{id}/attempts", null, Map.of("id", openExam), null, U2);

        // attemptsAllowed=2 → 第二次 attempt_no=2
        String twoAttempts = createExam(U1, "两次考试", null, null, 2);
        call("POST", "/api/learn/exams/{id}/attempts", null, Map.of("id", twoAttempts), null, U2);
        HttpExchange second = call("POST", "/api/learn/exams/{id}/attempts", null, Map.of("id", twoAttempts), null, U2);
        assertEquals(2, ((Map<String, Object>) ((LearnTestExchange.CapturedResponse) second.response()).body()).get("attemptNo"));

        // 窗口：open_at 未来 → 409；close_at 过去 → 409
        String futureExam = createExam(U1, "未开始考试", "2099-01-01T00:00:00+08:00", "2099-02-01T00:00:00+08:00", 1);
        expectFailure(ErrorCode.CONFLICT, "POST", "/api/learn/exams/{id}/attempts", null, Map.of("id", futureExam), null, U2);
        String pastExam = createExam(U1, "已结束考试", "2020-01-01T00:00:00+08:00", "2020-02-01T00:00:00+08:00", 1);
        expectFailure(ErrorCode.CONFLICT, "POST", "/api/learn/exams/{id}/attempts", null, Map.of("id", pastExam), null, U2);

        // owner 免报名开考（teacher/owner 角色通道）
        HttpExchange ownerStart = call("POST", "/api/learn/exams/{id}/attempts", null, Map.of("id", openExam), null, U1);
        assertEquals(200, ((LearnTestExchange.CapturedResponse) ownerStart.response()).status());
    }

    // ---------- 答卷保存 ----------

    @Test
    @DisplayName("答卷增量保存：uk 幂等 upsert（同题重save 单行+rev+1）；批量；跨考试题目 404；缺 responseJson 400；显式 null 清空")
    @SuppressWarnings("unchecked")
    void answerSaveUpsertIdempotent() throws Exception {
        String examId = createExam(U1, "答卷考试", null, null, 1);
        String q1 = createQuestion(U1, examId, "single_choice", "s1", "[\"A\",\"B\"]", "\"A\"");
        String q2 = createQuestion(U1, examId, "true_false", "s2", null, "true");
        String otherExam = createExam(U1, "他卷", null, null, 1);
        String otherQ = createQuestion(U1, otherExam, "essay", "sx", null, null);
        enroll(U2, courseId);
        String attemptId = startAttempt(U2, examId);

        Map<String, Object> batch = (Map<String, Object>) ((LearnTestExchange.CapturedResponse)
                call("PUT", "/api/learn/attempts/{id}/answers", null, Map.of("id", attemptId),
                        "{\"answers\":[{\"questionId\":\"" + q1 + "\",\"responseJson\":\"A\"},"
                                + "{\"questionId\":\"" + q2 + "\",\"responseJson\":\"true\"}]}", U2).response()).body();
        assertEquals(2, batch.get("saved"));

        // 同题重save → 单行更新（rev+1），不新增
        Map<String, Object> resp2 = (Map<String, Object>) ((LearnTestExchange.CapturedResponse)
                call("PUT", "/api/learn/attempts/{id}/answers", null, Map.of("id", attemptId),
                        "{\"answers\":[{\"questionId\":\"" + q1 + "\",\"responseJson\":\"B\"}]}", U2).response()).body();
        assertEquals(1, resp2.get("saved"));
        List<Answer> q1Rows = data.mapper(AnswerMapper.class).listByAttemptId(attemptId).stream()
                .filter(x -> q1.equals(x.getQuestionId())).toList();
        assertEquals(1, q1Rows.size(), "uk(attempt_id,question_id) 幂等：同题单行");
        assertEquals("B", q1Rows.get(0).getResponseJson());
        assertEquals(1, q1Rows.get(0).getRev(), "重save rev+1");

        // 显式 null = 清空
        call("PUT", "/api/learn/attempts/{id}/answers", null, Map.of("id", attemptId),
                "{\"answers\":[{\"questionId\":\"" + q1 + "\",\"responseJson\":null}]}", U2);
        assertNull(data.mapper(AnswerMapper.class).listByAttemptId(attemptId).stream()
                .filter(x -> q1.equals(x.getQuestionId())).findFirst().orElseThrow().getResponseJson());

        expectFailure(ErrorCode.NOT_FOUND, "PUT", "/api/learn/attempts/{id}/answers", null, Map.of("id", attemptId),
                "{\"answers\":[{\"questionId\":\"" + otherQ + "\",\"responseJson\":\"x\"}]}", U2);
        expectFailure(ErrorCode.BAD_REQUEST, "PUT", "/api/learn/attempts/{id}/answers", null, Map.of("id", attemptId),
                "{\"answers\":[{\"questionId\":\"" + q1 + "\"}]}", U2);
        expectFailure(ErrorCode.BAD_REQUEST, "PUT", "/api/learn/attempts/{id}/answers", null, Map.of("id", attemptId),
                "{\"answers\":{}}", U2);
    }

    @Test
    @DisplayName("答卷锁定：submitted 后只读 409；expired 终态 409；close_at 后写入截止 409（服务端优先）")
    @SuppressWarnings("unchecked")
    void answerSaveLocks() throws Exception {
        String examId = createExam(U1, "锁定考试", null, null, 1);
        String q1 = createQuestion(U1, examId, "single_choice", "s1", "[\"A\"]", "\"A\"");
        enroll(U2, courseId);
        String attemptId = startAttempt(U2, examId);
        String body = "{\"answers\":[{\"questionId\":\"" + q1 + "\",\"responseJson\":\"A\"}]}";

        // close_at 写入截止（双时钟服务端侧）：先以未来窗口开考，再改 close_at 到过去模拟窗口关闭
        String liveExam = createExam(U1, "活窗口考试", null, "2099-01-01T00:00:00+08:00", 1);
        String qlive = createQuestion(U1, liveExam, "single_choice", "sl", "[\"A\"]", "\"A\"");
        String liveAttempt = startAttempt(U2, liveExam);
        call("PUT", "/api/learn/exams/{id}", null, Map.of("id", liveExam),
                "{\"rev\":0,\"closeAt\":\"2020-01-02T00:00:00+08:00\"}", U1);
        expectFailure(ErrorCode.CONFLICT, "PUT", "/api/learn/attempts/{id}/answers", null, Map.of("id", liveAttempt),
                "{\"answers\":[{\"questionId\":\"" + qlive + "\",\"responseJson\":\"A\"}]}", U2);

        // submitted 后只读
        call("PUT", "/api/learn/attempts/{id}", null, Map.of("id", attemptId), "{\"status\":\"submitted\"}", U2);
        expectFailure(ErrorCode.CONFLICT, "PUT", "/api/learn/attempts/{id}/answers", null, Map.of("id", attemptId), body, U2);

        // expired 终态
        String exam2 = createExam(U1, "过期尝试考试", null, null, 1);
        enroll(U3, courseId);
        String attempt2 = startAttempt(U3, exam2);
        call("PUT", "/api/learn/attempts/{id}", null, Map.of("id", attempt2), "{\"status\":\"expired\"}", U3);
        expectFailure(ErrorCode.CONFLICT, "PUT", "/api/learn/attempts/{id}/answers", null, Map.of("id", attempt2),
                "{\"answers\":[{\"questionId\":\"" + q1 + "\",\"responseJson\":\"A\"}]}", U3);
    }

    // ---------- 交卷/过期 ----------

    @Test
    @DisplayName("交卷：in_progress→submitted 锁定（submittedAt+durationUsedSec 留痕）；二次 PUT 409；非法目标态 422；非本人 404")
    @SuppressWarnings("unchecked")
    void attemptSubmitLockAndDuration() throws Exception {
        String examId = createExam(U1, "交卷考试", null, null, 1);
        enroll(U2, courseId);
        String attemptId = startAttempt(U2, examId);
        HttpExchange submitted = call("PUT", "/api/learn/attempts/{id}", null, Map.of("id", attemptId),
                "{\"status\":\"submitted\",\"durationUsedSec\":1234}", U2);
        Map<String, Object> body = (Map<String, Object>) ((LearnTestExchange.CapturedResponse) submitted.response()).body();
        assertEquals("submitted", body.get("status"));
        assertNotNull(body.get("submittedAt"));
        assertEquals(1234, body.get("durationUsedSec"));

        expectFailure(ErrorCode.CONFLICT, "PUT", "/api/learn/attempts/{id}", null, Map.of("id", attemptId),
                "{\"status\":\"submitted\"}", U2);
        expectFailure(ErrorCode.VALIDATION, "PUT", "/api/learn/attempts/{id}", null, Map.of("id", attemptId),
                "{\"status\":\"graded\"}", U2);
        expectFailure(ErrorCode.VALIDATION, "PUT", "/api/learn/attempts/{id}", null, Map.of("id", attemptId),
                "{\"status\":\"in_progress\"}", U2);
        expectFailure(ErrorCode.NOT_FOUND, "PUT", "/api/learn/attempts/{id}", null, Map.of("id", attemptId),
                "{\"status\":\"submitted\"}", U3);
    }

    @Test
    @DisplayName("expired 终态：in_progress→expired 后答卷/交卷/评分全 409")
    @SuppressWarnings("unchecked")
    void attemptExpireTerminal() throws Exception {
        String examId = createExam(U1, "过期考试", null, null, 1);
        String q1 = createQuestion(U1, examId, "single_choice", "s1", "[\"A\"]", "\"A\"");
        enroll(U2, courseId);
        String attemptId = startAttempt(U2, examId);
        HttpExchange expired = call("PUT", "/api/learn/attempts/{id}", null, Map.of("id", attemptId),
                "{\"status\":\"expired\"}", U2);
        assertEquals("expired", ((Map<String, Object>) ((LearnTestExchange.CapturedResponse) expired.response()).body()).get("status"));
        expectFailure(ErrorCode.CONFLICT, "PUT", "/api/learn/attempts/{id}/answers", null, Map.of("id", attemptId),
                "{\"answers\":[{\"questionId\":\"" + q1 + "\",\"responseJson\":\"A\"}]}", U2);
        expectFailure(ErrorCode.CONFLICT, "PUT", "/api/learn/attempts/{id}", null, Map.of("id", attemptId),
                "{\"status\":\"submitted\"}", U2);
        expectFailure(ErrorCode.CONFLICT, "POST", "/api/learn/attempts/{id}/grade", null, Map.of("id", attemptId), "{}", U2);
    }

    // ---------- 自动评分（金样题库：一致率 100%） ----------

    @Test
    @DisplayName("自动评分金样题库：客观题四值全归一化形态（大小写/空白/多选顺序/真假同义/JSON 对象与数组）一致率 100%")
    @SuppressWarnings("unchecked")
    void autoGradeGoldenBank100Percent() throws Exception {
        String examId = createExam(U1, "金样考试", null, null, 1);
        // 金样题库（answerJson 覆盖 JSON 裸串/对象/数组形态；responseJson 覆盖归一化变体）
        String qSingle = createQuestion(U1, examId, "single_choice", "单选", "[\"A\",\"B\",\"C\"]", "{\"answer\":\"b\"}");
        String qMulti = createQuestion(U1, examId, "multi_choice", "多选", "[\"A\",\"B\",\"C\",\"D\"]", "[\"C\",\"A\"]");
        String qBool = createQuestion(U1, examId, "true_false", "判断", null, "\"yes\"");
        String qFill = createQuestion(U1, examId, "fill_blank", "填空", null, "\"Paris\"");
        String qSubjective = createQuestion(U1, examId, "short_answer", "主观", null, null);
        // 题分值调定（score 缺省 1 不影响一致率断言；此处按题设分值）
        setQuestionScore(qSingle, 10);
        setQuestionScore(qMulti, 20);
        setQuestionScore(qBool, 10);
        setQuestionScore(qFill, 10);
        setQuestionScore(qSubjective, 10);

        enroll(U2, courseId);
        String attemptId = startAttempt(U2, examId);
        // 全对（含归一化变体：小写/空白/顺序无关/同义/大小写不敏感）
        call("PUT", "/api/learn/attempts/{id}/answers", null, Map.of("id", attemptId),
                "{\"answers\":["
                        + "{\"questionId\":\"" + qSingle + "\",\"responseJson\":\" B \"},"
                        + "{\"questionId\":\"" + qMulti + "\",\"responseJson\":\"A,C\"},"
                        + "{\"questionId\":\"" + qBool + "\",\"responseJson\":\"TRUE\"},"
                        + "{\"questionId\":\"" + qFill + "\",\"responseJson\":\" paris\"},"
                        + "{\"questionId\":\"" + qSubjective + "\",\"responseJson\":\"自由作答\"}]}", U2);
        call("PUT", "/api/learn/attempts/{id}", null, Map.of("id", attemptId), "{\"status\":\"submitted\"}", U2);
        Map<String, Object> graded = (Map<String, Object>) ((LearnTestExchange.CapturedResponse)
                call("POST", "/api/learn/attempts/{id}/grade", null, Map.of("id", attemptId), "{}", U2).response()).body();
        Map<String, Object> attempt = (Map<String, Object>) graded.get("attempt");
        assertEquals("submitted", attempt.get("status"), "主观题待批改 → 维持 submitted");
        assertNull(attempt.get("score"), "存在待批改主观题 → score 暂不计");
        assertEquals(1, ((List<Object>) graded.get("pendingSubjective")).size());

        // 教师批改主观题 → graded + 总分=客观全对 50 + 主观分
        seedTeacher(U3);
        Map<String, Object> graded2 = (Map<String, Object>) ((LearnTestExchange.CapturedResponse)
                call("POST", "/api/learn/attempts/{id}/grade", null, Map.of("id", attemptId),
                        "{\"scores\":{\"" + qSubjective + "\":7}}", U3).response()).body();
        Map<String, Object> attempt2 = (Map<String, Object>) graded2.get("attempt");
        assertEquals("graded", attempt2.get("status"));
        assertEquals(57, attempt2.get("score"), "客观 10+20+10+10=50 全对 + 主观 7 = 57");
        assertEquals(4, graded2.get("autoGraded"));

        // 重评幂等：同结果（graded 状态与 score 不变）
        Map<String, Object> graded3 = (Map<String, Object>) ((LearnTestExchange.CapturedResponse)
                call("POST", "/api/learn/attempts/{id}/grade", null, Map.of("id", attemptId), "{}", U3).response()).body();
        Map<String, Object> attempt3 = (Map<String, Object>) graded3.get("attempt");
        assertEquals("graded", attempt3.get("status"));
        assertEquals(57, attempt3.get("score"), "重评幂等：同输入同结果");
    }

    @Test
    @DisplayName("自动评分错答/漏答：客观题错答=0、漏答=0 不落行；全客观题卷交卷即评（graded）")
    @SuppressWarnings("unchecked")
    void autoGradeWrongAndMissing() throws Exception {
        String examId = createExam(U1, "错答考试", null, null, 1);
        String qRight = createQuestion(U1, examId, "single_choice", "对", "[\"A\",\"B\"]", "\"A\"");
        String qWrong = createQuestion(U1, examId, "single_choice", "错", "[\"A\",\"B\"]", "\"A\"");
        String qMissing = createQuestion(U1, examId, "multi_choice", "漏", "[\"A\",\"B\"]", "\"A\"");
        setQuestionScore(qRight, 5);
        setQuestionScore(qWrong, 5);
        setQuestionScore(qMissing, 5);
        enroll(U2, courseId);
        String attemptId = startAttempt(U2, examId);
        call("PUT", "/api/learn/attempts/{id}/answers", null, Map.of("id", attemptId),
                "{\"answers\":["
                        + "{\"questionId\":\"" + qRight + "\",\"responseJson\":\"A\"},"
                        + "{\"questionId\":\"" + qWrong + "\",\"responseJson\":\"B\"}]}", U2);
        call("PUT", "/api/learn/attempts/{id}", null, Map.of("id", attemptId), "{\"status\":\"submitted\"}", U2);
        Map<String, Object> graded = (Map<String, Object>) ((LearnTestExchange.CapturedResponse)
                call("POST", "/api/learn/attempts/{id}/grade", null, Map.of("id", attemptId), "{}", U2).response()).body();
        Map<String, Object> attempt = (Map<String, Object>) graded.get("attempt");
        assertEquals("graded", attempt.get("status"), "全客观题：评分即终态");
        assertEquals(5, attempt.get("score"), "对 5 + 错 0 + 漏 0 = 5");
        assertEquals(3, graded.get("autoGraded"));
        // 漏答题不落行
        long missingRows = data.mapper(AnswerMapper.class).listByAttemptId(attemptId).stream()
                .filter(x -> qMissing.equals(x.getQuestionId())).count();
        assertEquals(0, missingRows, "漏答客观题不落行（记 0 分）");
        // 错答行 graded_by=system
        Answer wrongRow = data.mapper(AnswerMapper.class).listByAttemptId(attemptId).stream()
                .filter(x -> qWrong.equals(x.getQuestionId())).findFirst().orElseThrow();
        assertEquals(0, wrongRow.getAwardedScore());
        assertEquals("system", wrongRow.getGradedBy());
    }

    // ---------- 评分状态与权限 ----------

    @Test
    @DisplayName("评分前置：in_progress 未交卷 409；非本人非教师 404；非教师携带 scores 422；分值越界 422")
    @SuppressWarnings("unchecked")
    void gradeStateAndPermission() throws Exception {
        String examId = createExam(U1, "评分权限考试", null, null, 1);
        String q1 = createQuestion(U1, examId, "essay", "论述", null, null);
        enroll(U2, courseId);
        String attemptId = startAttempt(U2, examId);
        // 未交卷 → 409
        expectFailure(ErrorCode.CONFLICT, "POST", "/api/learn/attempts/{id}/grade", null, Map.of("id", attemptId), "{}", U2);
        call("PUT", "/api/learn/attempts/{id}", null, Map.of("id", attemptId), "{\"status\":\"submitted\"}", U2);
        // 非本人非教师 → 404
        expectFailure(ErrorCode.NOT_FOUND, "POST", "/api/learn/attempts/{id}/grade", null, Map.of("id", attemptId), "{}", U3);
        // 本人（学生）携带 scores → 422（主观题批改须 teacher）
        expectFailure(ErrorCode.VALIDATION, "POST", "/api/learn/attempts/{id}/grade", null, Map.of("id", attemptId),
                "{\"scores\":{\"" + q1 + "\":5}}", U2);
        // 分值越界（题分值 1）→ 422
        seedTeacher(U3);
        expectFailure(ErrorCode.VALIDATION, "POST", "/api/learn/attempts/{id}/grade", null, Map.of("id", attemptId),
                "{\"scores\":{\"" + q1 + "\":5}}", U3);
        // 合法批改 → graded
        HttpExchange ok = call("POST", "/api/learn/attempts/{id}/grade", null, Map.of("id", attemptId),
                "{\"scores\":{\"" + q1 + "\":1}}", U3);
        assertEquals(200, ((LearnTestExchange.CapturedResponse) ok.response()).status());
        assertEquals("graded", ((Map<String, Object>) ((Map<String, Object>)
                ((LearnTestExchange.CapturedResponse) ok.response()).body()).get("attempt")).get("status"));
    }

    @Test
    @DisplayName("尝试访问面：详情/答卷列表——本人 200、他人学生 404、teacher 200；列表 owner/teacher=全量")
    @SuppressWarnings("unchecked")
    void attemptAccessScope() throws Exception {
        String examId = createExam(U1, "访问面考试", null, null, 2);
        enroll(U2, courseId);
        enroll(U3, courseId);
        String u2Attempt = startAttempt(U2, examId);
        startAttempt(U3, examId);
        assertEquals(200, ((LearnTestExchange.CapturedResponse)
                call("GET", "/api/learn/attempts/{id}", null, Map.of("id", u2Attempt), null, U2).response()).status());
        expectFailure(ErrorCode.NOT_FOUND, "GET", "/api/learn/attempts/{id}", null, Map.of("id", u2Attempt), null, U3);
        seedTeacher(U3);
        assertEquals(200, ((LearnTestExchange.CapturedResponse)
                call("GET", "/api/learn/attempts/{id}", null, Map.of("id", u2Attempt), null, U3).response()).status());
        // 尝试列表：teacher=全量（2）；学生=仅本人（1）
        HttpExchange teacherList = call("GET", "/api/learn/exams/{id}/attempts", null, Map.of("id", examId), null, U3);
        assertEquals(2, ((List<Object>) ((Map<String, Object>) ((LearnTestExchange.CapturedResponse)
                teacherList.response()).body()).get("items")).size());
        HttpExchange studentList = call("GET", "/api/learn/exams/{id}/attempts", null, Map.of("id", examId), null, U2);
        assertEquals(1, ((List<Object>) ((Map<String, Object>) ((LearnTestExchange.CapturedResponse)
                studentList.response()).body()).get("items")).size());
    }

    @Test
    @DisplayName("脱敏回归（考生视角闭环）：交卷前题目答案脱敏；交卷后（submitted）答案解锁可见")
    @SuppressWarnings("unchecked")
    void maskingUnlockedAfterSubmit() throws Exception {
        String examId = createExam(U1, "脱敏闭环考试", null, null, 1);
        String q1 = createQuestion(U1, examId, "single_choice", "s1", "[\"A\"]", "\"A\"");
        enroll(U2, courseId);
        HttpExchange before = call("GET", "/api/learn/exams/{id}/questions", null, Map.of("id", examId), null, U2);
        Map<String, Object> beforeItem = (Map<String, Object>) ((List<Object>)
                ((Map<String, Object>) ((LearnTestExchange.CapturedResponse) before.response()).body()).get("items")).get(0);
        assertNull(beforeItem.get("answerJson"), "交卷前脱敏");

        String attemptId = startAttempt(U2, examId);
        call("PUT", "/api/learn/attempts/{id}/answers", null, Map.of("id", attemptId),
                "{\"answers\":[{\"questionId\":\"" + q1 + "\",\"responseJson\":\"A\"}]}", U2);
        call("PUT", "/api/learn/attempts/{id}", null, Map.of("id", attemptId), "{\"status\":\"submitted\"}", U2);
        HttpExchange after = call("GET", "/api/learn/exams/{id}/questions", null, Map.of("id", examId), null, U2);
        Map<String, Object> afterItem = (Map<String, Object>) ((List<Object>)
                ((Map<String, Object>) ((LearnTestExchange.CapturedResponse) after.response()).body()).get("items")).get(0);
        assertEquals("A", afterItem.get("answerJson"), "交卷后（submitted ∈ 下发集）答案解锁");
    }

    @Test
    @DisplayName("路由注册完整性：考试组下（attempt/answer/grade）7 方法路由全部注册")
    void attemptRoutesAllRegistered() {
        String[][] routes = {
                {"GET", "/api/learn/exams/{id}/attempts"},
                {"POST", "/api/learn/exams/{id}/attempts"},
                {"GET", "/api/learn/attempts/{id}"},
                {"PUT", "/api/learn/attempts/{id}"},
                {"GET", "/api/learn/attempts/{id}/answers"},
                {"PUT", "/api/learn/attempts/{id}/answers"},
                {"POST", "/api/learn/attempts/{id}/grade"},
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

    private String createExam(String userId, String title, String openAt, String closeAt, int attemptsAllowed) throws Exception {
        StringBuilder payload = new StringBuilder("{\"courseId\":\"" + courseId + "\",\"title\":\"" + title + "\",\"attemptsAllowed\":" + attemptsAllowed);
        if (openAt != null) {
            payload.append(",\"openAt\":\"").append(openAt).append("\"");
        }
        if (closeAt != null) {
            payload.append(",\"closeAt\":\"").append(closeAt).append("\"");
        }
        payload.append("}");
        HttpExchange created = call("POST", "/api/learn/exams", null, Map.of(), payload.toString(), userId);
        assertEquals(200, ((LearnTestExchange.CapturedResponse) created.response()).status());
        return (String) ((Map<String, Object>) ((LearnTestExchange.CapturedResponse) created.response()).body()).get("id");
    }

    private String createQuestion(String userId, String examId, String kind, String stem, String optionsJson, String answerJson) throws Exception {
        StringBuilder payload = new StringBuilder("{\"kind\":\"" + kind + "\",\"stem\":\"" + stem + "\"");
        if (optionsJson != null) {
            payload.append(",\"optionsJson\":").append(optionsJson);
        }
        if (answerJson != null) {
            payload.append(",\"answerJson\":").append(answerJson);
        }
        payload.append("}");
        HttpExchange created = call("POST", "/api/learn/exams/{id}/questions", null, Map.of("id", examId), payload.toString(), userId);
        assertEquals(200, ((LearnTestExchange.CapturedResponse) created.response()).status());
        return (String) ((Map<String, Object>) ((LearnTestExchange.CapturedResponse) created.response()).body()).get("id");
    }

    private void setQuestionScore(String questionId, int score) {
        com.bb_docs.hermitix.learn.model.Question question =
                data.mapper(com.bb_docs.hermitix.learn.mapper.QuestionMapper.class).findById(questionId);
        question.setScore(score);
        question.setRev(question.getRev() + 1);
        question.setUpdatedAt(LocalDateTime.now());
        data.mapper(com.bb_docs.hermitix.learn.mapper.QuestionMapper.class).update(question);
    }

    private void enroll(String userId, String courseId) throws Exception {
        HttpExchange enrolled = call("POST", "/api/learn/courses/{id}/enroll", null, Map.of("id", courseId), null, userId);
        assertEquals(200, ((LearnTestExchange.CapturedResponse) enrolled.response()).status());
    }

    private String startAttempt(String userId, String examId) throws Exception {
        HttpExchange started = call("POST", "/api/learn/exams/{id}/attempts", null, Map.of("id", examId), null, userId);
        assertEquals(200, ((LearnTestExchange.CapturedResponse) started.response()).status());
        return (String) ((Map<String, Object>) ((LearnTestExchange.CapturedResponse) started.response()).body()).get("id");
    }

    private void seedTeacher(String userId) {
        CourseMember member = new CourseMember();
        member.setId(UUID.randomUUID().toString());
        member.setCourseId(courseId);
        member.setUserId(userId);
        member.setRole("teacher");
        member.setStatus("active");
        member.setUpdatedAt(LocalDateTime.now());
        member.setRev(0);
        member.setDeletedAt(null);
        data.mapper(com.bb_docs.hermitix.learn.mapper.CourseMemberMapper.class).insert(member);
    }
}

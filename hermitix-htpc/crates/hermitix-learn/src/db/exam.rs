//! 考试链四表仓储（03 卷 §4.6，迁移 0010）：exam / question / attempt / answer。
//! exam=镜像（只拉：T-LEARN-05；attempts_allowed≥1、open_at/close_at 窗口）。
//! question=镜像（只拉）：answer_json **缓存但不渲染**——服务端 graded 前已脱敏 + 本地 UI 双防（§L3.2）；
//! options_json/answer_json=payload 禁作过滤键（P4）；写入前过 serde_json 边界校验，拒绝非法 JSON 落库。
//! attempt=镜像+push（仅 submitted/graded）：uk_attempt 幂等锚；in_progress 不同步（§L3.4），
//! 查询侧仍可见（idx_attempt_user）。answer=镜像（只拉）：uk_answer；submitted 后只读；
//! response_json=payload 禁作过滤键，同样过 JSON 边界校验。
//! 全部函数泛型 Executor：调用方可传 &pool 或 &mut tx，兑现 P1 同库同事务红线。

/// payload JSON 边界校验（DDL 声明 options_json/answer_json/response_json 为 JSON payload）：
/// 客户端构造的负载在写入前过 serde_json 解析，非法 JSON 直接拒绝，
/// 避免本地缓存落下读取侧无法解析的垃圾行。
fn validate_json_opt(payload: Option<&str>) -> Result<(), sqlx::Error> {
    match payload {
        Some(s) => serde_json::from_str::<serde_json::Value>(s)
            .map(|_| ())
            .map_err(|e| sqlx::Error::Protocol(format!("payload 非合法 JSON: {e}"))),
        None => Ok(()),
    }
}

// ====== exam（LRN-E09；attempts_allowed≥1，open_at/close_at 窗口） ======

/// exam 镜像行（created_at/updated_at 由 DB 自管，不入投影）。
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct ExamRow {
    pub id: String,
    pub course_id: String,
    pub title: String,
    pub description: Option<String>,
    pub duration_minutes: Option<i64>,
    /// 冗余统计列（服务端草案同）：列表免 COUNT。
    pub question_count: Option<i64>,
    pub max_score: Option<i64>,
    pub pass_score: Option<i64>,
    /// 允许作答次数（DB CHECK >= 1）。
    pub attempts_allowed: i64,
    pub open_at: Option<String>,
    pub close_at: Option<String>,
    pub shuffle_questions: bool,
    pub server_rev: i64,
    pub deleted: bool,
    pub deleted_at: Option<String>,
}

const EXAM_HEAD: &str = "INSERT INTO exam(id, course_id, title, description, duration_minutes, \
     question_count, max_score, pass_score, attempts_allowed, open_at, close_at, \
     shuffle_questions, server_rev, deleted, deleted_at, updated_at) VALUES";

/// 单行 15 个业务列占位（updated_at 走 strftime TXT_NOW）；按行数重复生成，绝不拼值。
const EXAM_ROW: &str = "(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?, strftime('%Y-%m-%dT%H:%M:%fZ','now'))";

const EXAM_TAIL: &str = " \
     ON CONFLICT(id) DO UPDATE SET \
     course_id = excluded.course_id, title = excluded.title, \
     description = excluded.description, duration_minutes = excluded.duration_minutes, \
     question_count = excluded.question_count, max_score = excluded.max_score, \
     pass_score = excluded.pass_score, attempts_allowed = excluded.attempts_allowed, \
     open_at = excluded.open_at, close_at = excluded.close_at, \
     shuffle_questions = excluded.shuffle_questions, server_rev = excluded.server_rev, \
     deleted = excluded.deleted, deleted_at = excluded.deleted_at, \
     updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now')";

/// 整批镜像 upsert（服务端刷新语义，created_at 不动，二次执行幂等）。
pub async fn upsert_exams<'e, E>(executor: E, rows: &[ExamRow]) -> Result<u64, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    if rows.is_empty() {
        return Ok(0);
    }
    let mut sql = String::from(EXAM_HEAD);
    sql.push(' ');
    sql.push_str(EXAM_ROW);
    for _ in 1..rows.len() {
        sql.push(',');
        sql.push_str(EXAM_ROW);
    }
    sql.push_str(EXAM_TAIL);
    let mut q = sqlx::query(&sql);
    for r in rows {
        q = q
            .bind(&r.id)
            .bind(&r.course_id)
            .bind(&r.title)
            .bind(r.description.as_deref())
            .bind(r.duration_minutes)
            .bind(r.question_count)
            .bind(r.max_score)
            .bind(r.pass_score)
            .bind(r.attempts_allowed)
            .bind(r.open_at.as_deref())
            .bind(r.close_at.as_deref())
            .bind(r.shuffle_questions)
            .bind(r.server_rev)
            .bind(r.deleted)
            .bind(r.deleted_at.as_deref());
    }
    let res = q.execute(executor).await?;
    Ok(res.rows_affected())
}

/// 全列回读（单 id；不存在返 None）。
pub async fn get_exam<'e, E>(executor: E, id: &str) -> Result<Option<ExamRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    const SQL: &str = "SELECT id, course_id, title, description, duration_minutes, \
         question_count, max_score, pass_score, attempts_allowed, open_at, close_at, \
         shuffle_questions, server_rev, deleted, deleted_at FROM exam WHERE id = ?";
    let row: Option<ExamRow> = sqlx::query_as(SQL)
        .bind(id)
        .fetch_optional(executor)
        .await?;
    Ok(row)
}

/// 课程考试列表（命中 idx_exam_course；排 deleted；按 open_at 升序）。
pub async fn list_exams_by_course<'e, E>(
    executor: E,
    course_id: &str,
) -> Result<Vec<ExamRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    const SQL: &str = "SELECT id, course_id, title, description, duration_minutes, \
         question_count, max_score, pass_score, attempts_allowed, open_at, close_at, \
         shuffle_questions, server_rev, deleted, deleted_at FROM exam \
         WHERE course_id = ? AND deleted = 0 ORDER BY open_at";
    let rows: Vec<ExamRow> = sqlx::query_as(SQL)
        .bind(course_id)
        .fetch_all(executor)
        .await?;
    Ok(rows)
}

/// 本地 tombstone（仅命中存活行；幂等，重复删返 0）。
pub async fn tombstone_exam<'e, E>(executor: E, id: &str) -> Result<u64, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let res = sqlx::query(
        "UPDATE exam SET deleted = 1, deleted_at = strftime('%Y-%m-%dT%H:%M:%fZ','now'), \
         updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id = ? AND deleted = 0",
    )
    .bind(id)
    .execute(executor)
    .await?;
    Ok(res.rows_affected())
}

// ====== question（LRN-E10；answer_json 缓存但不渲染） ======

/// question 镜像行（created_at/updated_at 由 DB 自管，不入投影）。
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct QuestionRow {
    pub id: String,
    pub exam_id: String,
    /// single_choice|multi_choice|true_false|fill_blank|short_answer|essay（DB CHECK 闭集）。
    pub kind: String,
    pub stem: String,
    /// [{key,text}]（payload，禁作过滤键 P4）。
    pub options_json: Option<String>,
    /// 正确答案：**缓存但不渲染**——服务端 graded 前已脱敏 + 本地 UI 双防（§L3.2）。
    pub answer_json: Option<String>,
    pub score: i64,
    pub sort_index: i64,
    pub explanation: Option<String>,
    pub server_rev: i64,
    pub deleted: bool,
    pub deleted_at: Option<String>,
}

const Q_HEAD: &str = "INSERT INTO question(id, exam_id, kind, stem, options_json, answer_json, \
     score, sort_index, explanation, server_rev, deleted, deleted_at, updated_at) VALUES";

/// 单行 12 个业务列占位（updated_at 走 strftime TXT_NOW）；按行数重复生成，绝不拼值。
const Q_ROW: &str = "(?,?,?,?,?,?,?,?,?,?,?,?, strftime('%Y-%m-%dT%H:%M:%fZ','now'))";

const Q_TAIL: &str = " \
     ON CONFLICT(id) DO UPDATE SET \
     exam_id = excluded.exam_id, kind = excluded.kind, stem = excluded.stem, \
     options_json = excluded.options_json, answer_json = excluded.answer_json, \
     score = excluded.score, sort_index = excluded.sort_index, \
     explanation = excluded.explanation, server_rev = excluded.server_rev, \
     deleted = excluded.deleted, deleted_at = excluded.deleted_at, \
     updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now')";

/// 整批镜像 upsert（服务端刷新语义，created_at 不动，二次执行幂等）。
/// options_json/answer_json 过 JSON 边界校验：非法负载整批拒绝、行不落库。
pub async fn upsert_questions<'e, E>(executor: E, rows: &[QuestionRow]) -> Result<u64, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    for r in rows {
        validate_json_opt(r.options_json.as_deref())?;
        validate_json_opt(r.answer_json.as_deref())?;
    }
    if rows.is_empty() {
        return Ok(0);
    }
    let mut sql = String::from(Q_HEAD);
    sql.push(' ');
    sql.push_str(Q_ROW);
    for _ in 1..rows.len() {
        sql.push(',');
        sql.push_str(Q_ROW);
    }
    sql.push_str(Q_TAIL);
    let mut q = sqlx::query(&sql);
    for r in rows {
        q = q
            .bind(&r.id)
            .bind(&r.exam_id)
            .bind(&r.kind)
            .bind(&r.stem)
            .bind(r.options_json.as_deref())
            .bind(r.answer_json.as_deref())
            .bind(r.score)
            .bind(r.sort_index)
            .bind(r.explanation.as_deref())
            .bind(r.server_rev)
            .bind(r.deleted)
            .bind(r.deleted_at.as_deref());
    }
    let res = q.execute(executor).await?;
    Ok(res.rows_affected())
}

/// 全列回读（单 id；不存在返 None）。
pub async fn get_question<'e, E>(executor: E, id: &str) -> Result<Option<QuestionRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    const SQL: &str = "SELECT id, exam_id, kind, stem, options_json, answer_json, score, \
         sort_index, explanation, server_rev, deleted, deleted_at FROM question WHERE id = ?";
    let row: Option<QuestionRow> = sqlx::query_as(SQL)
        .bind(id)
        .fetch_optional(executor)
        .await?;
    Ok(row)
}

/// 考试题目清单（命中 idx_q_exam；排 deleted；按 sort_index 升序）。
pub async fn list_questions_by_exam<'e, E>(
    executor: E,
    exam_id: &str,
) -> Result<Vec<QuestionRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    const SQL: &str = "SELECT id, exam_id, kind, stem, options_json, answer_json, score, \
         sort_index, explanation, server_rev, deleted, deleted_at FROM question \
         WHERE exam_id = ? AND deleted = 0 ORDER BY sort_index";
    let rows: Vec<QuestionRow> = sqlx::query_as(SQL)
        .bind(exam_id)
        .fetch_all(executor)
        .await?;
    Ok(rows)
}

/// 本地 tombstone（仅命中存活行；幂等，重复删返 0）。
pub async fn tombstone_question<'e, E>(executor: E, id: &str) -> Result<u64, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let res = sqlx::query(
        "UPDATE question SET deleted = 1, \
         deleted_at = strftime('%Y-%m-%dT%H:%M:%fZ','now'), \
         updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id = ? AND deleted = 0",
    )
    .bind(id)
    .execute(executor)
    .await?;
    Ok(res.rows_affected())
}

// ====== attempt（LRN-E11；uk_attempt 幂等锚；in_progress 不同步、查询侧可见） ======

/// attempt 镜像行（created_at/updated_at 由 DB 自管，不入投影）。
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct AttemptRow {
    pub id: String,
    pub exam_id: String,
    pub user_id: String,
    pub attempt_no: i64,
    /// in_progress|submitted|graded|expired（DB DEFAULT 'in_progress'）。
    pub status: String,
    pub started_at: Option<String>,
    pub submitted_at: Option<String>,
    pub duration_used_sec: Option<i64>,
    pub score: Option<i64>,
    pub server_rev: i64,
}

const ATT_HEAD: &str = "INSERT INTO attempt(id, exam_id, user_id, attempt_no, status, \
     started_at, submitted_at, duration_used_sec, score, server_rev, updated_at) VALUES";

/// 单行 10 个业务列占位（updated_at 走 strftime TXT_NOW）；按行数重复生成，绝不拼值。
const ATT_ROW: &str = "(?,?,?,?,?,?,?,?,?,?, strftime('%Y-%m-%dT%H:%M:%fZ','now'))";

const ATT_TAIL: &str = " \
     ON CONFLICT(id) DO UPDATE SET \
     exam_id = excluded.exam_id, user_id = excluded.user_id, \
     attempt_no = excluded.attempt_no, status = excluded.status, \
     started_at = excluded.started_at, submitted_at = excluded.submitted_at, \
     duration_used_sec = excluded.duration_used_sec, score = excluded.score, \
     server_rev = excluded.server_rev, updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now')";

/// 整批镜像 upsert（服务端刷新语义，created_at 不动，二次执行幂等）。
pub async fn upsert_attempts<'e, E>(executor: E, rows: &[AttemptRow]) -> Result<u64, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    if rows.is_empty() {
        return Ok(0);
    }
    let mut sql = String::from(ATT_HEAD);
    sql.push(' ');
    sql.push_str(ATT_ROW);
    for _ in 1..rows.len() {
        sql.push(',');
        sql.push_str(ATT_ROW);
    }
    sql.push_str(ATT_TAIL);
    let mut q = sqlx::query(&sql);
    for r in rows {
        q = q
            .bind(&r.id)
            .bind(&r.exam_id)
            .bind(&r.user_id)
            .bind(r.attempt_no)
            .bind(&r.status)
            .bind(r.started_at.as_deref())
            .bind(r.submitted_at.as_deref())
            .bind(r.duration_used_sec)
            .bind(r.score)
            .bind(r.server_rev);
    }
    let res = q.execute(executor).await?;
    Ok(res.rows_affected())
}

/// 全列回读（单 id；不存在返 None）。
pub async fn get_attempt<'e, E>(executor: E, id: &str) -> Result<Option<AttemptRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    const SQL: &str = "SELECT id, exam_id, user_id, attempt_no, status, started_at, \
         submitted_at, duration_used_sec, score, server_rev FROM attempt WHERE id = ?";
    let row: Option<AttemptRow> = sqlx::query_as(SQL)
        .bind(id)
        .fetch_optional(executor)
        .await?;
    Ok(row)
}

/// 考试会话列表（按 attempt_no 升序；含 in_progress——不同步但查询侧可见，§L3.4）。
pub async fn list_attempts_by_exam<'e, E>(
    executor: E,
    exam_id: &str,
) -> Result<Vec<AttemptRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    const SQL: &str = "SELECT id, exam_id, user_id, attempt_no, status, started_at, \
         submitted_at, duration_used_sec, score, server_rev FROM attempt \
         WHERE exam_id = ? ORDER BY attempt_no";
    let rows: Vec<AttemptRow> = sqlx::query_as(SQL)
        .bind(exam_id)
        .fetch_all(executor)
        .await?;
    Ok(rows)
}

/// 我的考试会话（命中 idx_attempt_user；按 started_at 倒序）。
pub async fn list_attempts_by_user<'e, E>(
    executor: E,
    user_id: &str,
) -> Result<Vec<AttemptRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    const SQL: &str = "SELECT id, exam_id, user_id, attempt_no, status, started_at, \
         submitted_at, duration_used_sec, score, server_rev FROM attempt \
         WHERE user_id = ? ORDER BY started_at DESC";
    let rows: Vec<AttemptRow> = sqlx::query_as(SQL)
        .bind(user_id)
        .fetch_all(executor)
        .await?;
    Ok(rows)
}

// ====== answer（LRN-E12；uk_answer；submitted 后只读） ======

/// answer 镜像行（created_at/updated_at 由 DB 自管，不入投影）。
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct AnswerRow {
    pub id: String,
    pub attempt_id: String,
    pub question_id: String,
    /// payload（禁作过滤键 P4）；写入前过 JSON 边界校验。
    pub response_json: Option<String>,
    pub awarded_score: Option<i64>,
    pub graded_by: Option<String>,
    pub graded_at: Option<String>,
}

const ANS_HEAD: &str = "INSERT INTO answer(id, attempt_id, question_id, response_json, \
     awarded_score, graded_by, graded_at, updated_at) VALUES";

/// 单行 7 个业务列占位（updated_at 走 strftime TXT_NOW）；按行数重复生成，绝不拼值。
const ANS_ROW: &str = "(?,?,?,?,?,?,?, strftime('%Y-%m-%dT%H:%M:%fZ','now'))";

const ANS_TAIL: &str = " \
     ON CONFLICT(id) DO UPDATE SET \
     attempt_id = excluded.attempt_id, question_id = excluded.question_id, \
     response_json = excluded.response_json, awarded_score = excluded.awarded_score, \
     graded_by = excluded.graded_by, graded_at = excluded.graded_at, \
     updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now')";

/// 整批镜像 upsert（服务端刷新语义，created_at 不动，二次执行幂等）。
/// response_json 过 JSON 边界校验：非法负载整批拒绝、行不落库。
pub async fn upsert_answers<'e, E>(executor: E, rows: &[AnswerRow]) -> Result<u64, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    for r in rows {
        validate_json_opt(r.response_json.as_deref())?;
    }
    if rows.is_empty() {
        return Ok(0);
    }
    let mut sql = String::from(ANS_HEAD);
    sql.push(' ');
    sql.push_str(ANS_ROW);
    for _ in 1..rows.len() {
        sql.push(',');
        sql.push_str(ANS_ROW);
    }
    sql.push_str(ANS_TAIL);
    let mut q = sqlx::query(&sql);
    for r in rows {
        q = q
            .bind(&r.id)
            .bind(&r.attempt_id)
            .bind(&r.question_id)
            .bind(r.response_json.as_deref())
            .bind(r.awarded_score)
            .bind(r.graded_by.as_deref())
            .bind(r.graded_at.as_deref());
    }
    let res = q.execute(executor).await?;
    Ok(res.rows_affected())
}

/// 全列回读（单 id；不存在返 None）。
pub async fn get_answer<'e, E>(executor: E, id: &str) -> Result<Option<AnswerRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    const SQL: &str = "SELECT id, attempt_id, question_id, response_json, awarded_score, \
         graded_by, graded_at FROM answer WHERE id = ?";
    let row: Option<AnswerRow> = sqlx::query_as(SQL)
        .bind(id)
        .fetch_optional(executor)
        .await?;
    Ok(row)
}

/// 会话作答清单（按 attempt_id 过滤；question_id 排序）。
pub async fn list_answers_by_attempt<'e, E>(
    executor: E,
    attempt_id: &str,
) -> Result<Vec<AnswerRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    const SQL: &str = "SELECT id, attempt_id, question_id, response_json, awarded_score, \
         graded_by, graded_at FROM answer WHERE attempt_id = ? ORDER BY question_id";
    let rows: Vec<AnswerRow> = sqlx::query_as(SQL)
        .bind(attempt_id)
        .fetch_all(executor)
        .await?;
    Ok(rows)
}

/// 按题目聚合（命中 idx_ans_question：本地统计入口；按 awarded_score 非空优先倒序）。
pub async fn list_answers_by_question<'e, E>(
    executor: E,
    question_id: &str,
) -> Result<Vec<AnswerRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    const SQL: &str = "SELECT id, attempt_id, question_id, response_json, awarded_score, \
         graded_by, graded_at FROM answer WHERE question_id = ? ORDER BY awarded_score DESC";
    let rows: Vec<AnswerRow> = sqlx::query_as(SQL)
        .bind(question_id)
        .fetch_all(executor)
        .await?;
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::run_migrations;
    use sqlx::SqlitePool;

    async fn pool() -> SqlitePool {
        let pool = crate::db::connect("sqlite::memory:").await.unwrap();
        run_migrations(&pool).await.unwrap();
        pool
    }

    fn exam(id: &str, open: &str, deleted: bool) -> ExamRow {
        ExamRow {
            id: id.into(),
            course_id: "c1".into(),
            title: format!("考试{id}"),
            description: None,
            duration_minutes: Some(60),
            question_count: Some(10),
            max_score: Some(100),
            pass_score: Some(60),
            attempts_allowed: 2,
            open_at: Some(open.into()),
            close_at: Some("2026-12-31T00:00:00.000Z".into()),
            shuffle_questions: false,
            server_rev: 0,
            deleted,
            deleted_at: None,
        }
    }

    fn q(id: &str, exam_id: &str, sort: i64, deleted: bool) -> QuestionRow {
        QuestionRow {
            id: id.into(),
            exam_id: exam_id.into(),
            kind: "single_choice".into(),
            stem: format!("题目{id}"),
            options_json: Some("[{\"key\":\"A\",\"text\":\"甲\"}]".into()),
            answer_json: Some("{\"key\":\"A\"}".into()),
            score: 5,
            sort_index: sort,
            explanation: None,
            server_rev: 0,
            deleted,
            deleted_at: None,
        }
    }

    fn att(id: &str, exam_id: &str, no: i64, status: &str) -> AttemptRow {
        AttemptRow {
            id: id.into(),
            exam_id: exam_id.into(),
            user_id: "u1".into(),
            attempt_no: no,
            status: status.into(),
            started_at: Some(format!("2026-11-0{no}T00:00:00.000Z")),
            submitted_at: None,
            duration_used_sec: Some(600),
            score: None,
            server_rev: 0,
        }
    }

    fn ans(id: &str, attempt_id: &str, question_id: &str) -> AnswerRow {
        AnswerRow {
            id: id.into(),
            attempt_id: attempt_id.into(),
            question_id: question_id.into(),
            response_json: Some("{\"key\":\"A\"}".into()),
            awarded_score: Some(5),
            graded_by: None,
            graded_at: None,
        }
    }

    /// exam upsert + open_at 升序列 + tombstone 收敛。
    #[tokio::test]
    async fn exam_upsert_and_open_order() {
        let pool = pool().await;
        let rows = vec![
            exam("x2", "2026-12-05T00:00:00.000Z", false),
            exam("x1", "2026-11-25T00:00:00.000Z", false),
            exam("x9", "2026-11-15T00:00:00.000Z", true),
        ];
        assert_eq!(upsert_exams(&pool, &rows).await.unwrap(), 3);
        assert_eq!(upsert_exams(&pool, &rows).await.unwrap(), 3);
        let read = get_exam(&pool, "x2").await.unwrap().expect("应读到");
        assert_eq!(read, rows[0]);
        let listed = list_exams_by_course(&pool, "c1").await.unwrap();
        assert_eq!(
            listed.iter().map(|e| e.id.as_str()).collect::<Vec<_>>(),
            vec!["x1", "x2"]
        );
        assert_eq!(tombstone_exam(&pool, "x1").await.unwrap(), 1);
        assert_eq!(list_exams_by_course(&pool, "c1").await.unwrap().len(), 1);
        assert_eq!(tombstone_exam(&pool, "x1").await.unwrap(), 0);
        // attempts_allowed=0 被 DB CHECK(>=1) 拒收。
        let mut zero = exam("xz", "2026-11-20T00:00:00.000Z", false);
        zero.attempts_allowed = 0;
        assert!(upsert_exams(&pool, &[zero]).await.is_err());
        assert_eq!(upsert_exams(&pool, &[]).await.unwrap(), 0);
    }

    /// question upsert：sort 保序 + answer_json 缓存可读 + 非法 JSON 边界拒绝 + tombstone。
    #[tokio::test]
    async fn question_upsert_and_json_guard() {
        let pool = pool().await;
        let rows = vec![
            q("q2", "x1", 20, false),
            q("q1", "x1", 10, false),
            q("q9", "x1", 30, true),
        ];
        assert_eq!(upsert_questions(&pool, &rows).await.unwrap(), 3);
        assert_eq!(upsert_questions(&pool, &rows).await.unwrap(), 3);
        let listed = list_questions_by_exam(&pool, "x1").await.unwrap();
        assert_eq!(
            listed.iter().map(|x| x.id.as_str()).collect::<Vec<_>>(),
            vec!["q1", "q2"],
            "按 sort_index 升序、排 deleted"
        );
        // answer_json 缓存可读（渲染禁令在 UI/服务端脱敏层，仓储只负责落库与回读）。
        let back = get_question(&pool, "q1").await.unwrap().unwrap();
        assert_eq!(back.answer_json.as_deref(), Some("{\"key\":\"A\"}"));
        // 非法 options_json/answer_json：整批拒绝、行不落库（边界校验先于 SQL 执行）。
        let mut bad_opt = q("q8", "x1", 40, false);
        bad_opt.options_json = Some("{not-json".into());
        assert!(upsert_questions(&pool, &[bad_opt]).await.is_err());
        assert!(get_question(&pool, "q8").await.unwrap().is_none());
        let mut bad_ans = q("q7", "x1", 50, false);
        bad_ans.answer_json = Some("not-json".into());
        assert!(upsert_questions(&pool, &[bad_ans]).await.is_err());
        assert!(get_question(&pool, "q7").await.unwrap().is_none());
        // kind 非法值被 DB CHECK 闭集拒收。
        let mut bad_kind = q("q6", "x1", 60, false);
        bad_kind.kind = "matrix".into();
        assert!(upsert_questions(&pool, &[bad_kind]).await.is_err());
        assert_eq!(tombstone_question(&pool, "q1").await.unwrap(), 1);
        assert_eq!(list_questions_by_exam(&pool, "x1").await.unwrap().len(), 1);
    }

    /// attempt upsert：uk_attempt 同 (exam,user,no) 拒收异 id + in_progress 查询侧可见。
    #[tokio::test]
    async fn attempt_upsert_and_unique_conflict() {
        let pool = pool().await;
        let rows = vec![
            att("t1", "x1", 1, "graded"),
            att("t2", "x1", 2, "in_progress"),
            att("t3", "x2", 1, "in_progress"),
        ];
        assert_eq!(upsert_attempts(&pool, &rows).await.unwrap(), 3);
        assert_eq!(upsert_attempts(&pool, &rows).await.unwrap(), 3);
        let by_exam = list_attempts_by_exam(&pool, "x1").await.unwrap();
        assert_eq!(
            by_exam.iter().map(|t| t.attempt_no).collect::<Vec<_>>(),
            vec![1, 2]
        );
        // in_progress 不同步（§L3.4）但查询侧可见。
        assert!(by_exam.iter().any(|t| t.status == "in_progress"));
        // 异 id 同 (exam_id, user_id, attempt_no)：uk_attempt 拒收。
        assert!(upsert_attempts(&pool, &[att("t9", "x1", 1, "graded")])
            .await
            .is_err());
        // 同 id 状态推进（submitted/graded 才是 push 面，LRN-E11）。
        let mut done = att("t2", "x1", 2, "submitted");
        done.score = Some(85);
        assert_eq!(upsert_attempts(&pool, &[done]).await.unwrap(), 1);
        let back = get_attempt(&pool, "t2").await.unwrap().unwrap();
        assert_eq!(back.status, "submitted");
        assert_eq!(back.score, Some(85));
        assert_eq!(list_attempts_by_user(&pool, "u1").await.unwrap().len(), 3);
        assert_eq!(upsert_attempts(&pool, &[]).await.unwrap(), 0);
    }

    /// answer upsert：uk_answer 拒收重复作答 + 按题目聚合 + response_json 边界拒绝。
    #[tokio::test]
    async fn answer_upsert_and_unique_conflict() {
        let pool = pool().await;
        let rows = vec![
            ans("n1", "t1", "q1"),
            ans("n2", "t1", "q2"),
            ans("n3", "t2", "q1"),
        ];
        assert_eq!(upsert_answers(&pool, &rows).await.unwrap(), 3);
        assert_eq!(upsert_answers(&pool, &rows).await.unwrap(), 3);
        let by_attempt = list_answers_by_attempt(&pool, "t1").await.unwrap();
        assert_eq!(
            by_attempt
                .iter()
                .map(|a| a.question_id.as_str())
                .collect::<Vec<_>>(),
            vec!["q1", "q2"]
        );
        // 异 id 同 (attempt_id, question_id)：uk_answer 拒收。
        assert!(upsert_answers(&pool, &[ans("n9", "t1", "q1")])
            .await
            .is_err());
        // idx_ans_question：按题目聚合（q1 两条，awarded_score 倒序）。
        let by_q = list_answers_by_question(&pool, "q1").await.unwrap();
        assert_eq!(by_q.len(), 2);
        assert!(list_answers_by_question(&pool, "ghost")
            .await
            .unwrap()
            .is_empty());
        // 非法 response_json 拒绝、行不落库。
        let mut bad = ans("n8", "t1", "q8");
        bad.response_json = Some("[broken".into());
        assert!(upsert_answers(&pool, &[bad]).await.is_err());
        assert!(get_answer(&pool, "n8").await.unwrap().is_none());
        assert_eq!(upsert_answers(&pool, &[]).await.unwrap(), 0);
    }
}

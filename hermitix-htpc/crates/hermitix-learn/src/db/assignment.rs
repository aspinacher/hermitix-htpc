//! 作业链两表仓储（03 卷 §4.6，迁移 0010）：assignment / submission。
//! assignment=镜像（只拉：T-LEARN-05）；idx_asg_course 服务课程作业列表 + COM-05 到期提示。
//! submission=镜像+双向（LRN-E08；单写者天然无 LWW）；(assignment_id,user_id,version) 唯一键=
//! 版本化提交的幂等锚；file_key=I2 二进制走 S3。
//! 全部函数泛型 Executor：调用方可传 &pool 或 &mut tx，兑现 P1 同库同事务红线。

// ====== assignment（LRN-E07；submission_type 四值闭集） ======

/// assignment 镜像行（created_at/updated_at 由 DB 自管，不入投影）。
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct AssignmentRow {
    pub id: String,
    pub course_id: String,
    pub lesson_id: Option<String>,
    pub title: String,
    pub description: Option<String>,
    /// text|file|url|none（DB CHECK 闭集）。
    pub submission_type: String,
    /// 服务 COM-05 到期提示键。
    pub due_at: Option<String>,
    pub max_score: Option<i64>,
    pub allow_late: bool,
    pub server_rev: i64,
    pub deleted: bool,
    pub deleted_at: Option<String>,
}

const ASG_HEAD: &str = "INSERT INTO assignment(id, course_id, lesson_id, title, description, \
     submission_type, due_at, max_score, allow_late, server_rev, deleted, deleted_at, \
     updated_at) VALUES";

/// 单行 15 个业务列占位（updated_at 走 strftime TXT_NOW）；按行数重复生成，绝不拼值。
const ASG_ROW: &str = "(?,?,?,?,?,?,?,?,?,?,?,?, strftime('%Y-%m-%dT%H:%M:%fZ','now'))";

const ASG_TAIL: &str = " \
     ON CONFLICT(id) DO UPDATE SET \
     course_id = excluded.course_id, lesson_id = excluded.lesson_id, \
     title = excluded.title, description = excluded.description, \
     submission_type = excluded.submission_type, due_at = excluded.due_at, \
     max_score = excluded.max_score, allow_late = excluded.allow_late, \
     server_rev = excluded.server_rev, deleted = excluded.deleted, \
     deleted_at = excluded.deleted_at, updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now')";

/// 整批镜像 upsert（服务端刷新语义，created_at 不动，二次执行幂等）。
pub async fn upsert_assignments<'e, E>(
    executor: E,
    rows: &[AssignmentRow],
) -> Result<u64, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    if rows.is_empty() {
        return Ok(0);
    }
    let mut sql = String::from(ASG_HEAD);
    sql.push(' ');
    sql.push_str(ASG_ROW);
    for _ in 1..rows.len() {
        sql.push(',');
        sql.push_str(ASG_ROW);
    }
    sql.push_str(ASG_TAIL);
    let mut q = sqlx::query(&sql);
    for r in rows {
        q = q
            .bind(&r.id)
            .bind(&r.course_id)
            .bind(r.lesson_id.as_deref())
            .bind(&r.title)
            .bind(r.description.as_deref())
            .bind(&r.submission_type)
            .bind(r.due_at.as_deref())
            .bind(r.max_score)
            .bind(r.allow_late)
            .bind(r.server_rev)
            .bind(r.deleted)
            .bind(r.deleted_at.as_deref());
    }
    let res = q.execute(executor).await?;
    Ok(res.rows_affected())
}

/// 全列回读（单 id；不存在返 None）。
pub async fn get_assignment<'e, E>(
    executor: E,
    id: &str,
) -> Result<Option<AssignmentRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    const SQL: &str = "SELECT id, course_id, lesson_id, title, description, submission_type, \
         due_at, max_score, allow_late, server_rev, deleted, deleted_at \
         FROM assignment WHERE id = ?";
    let row: Option<AssignmentRow> = sqlx::query_as(SQL)
        .bind(id)
        .fetch_optional(executor)
        .await?;
    Ok(row)
}

/// 课程作业列表（命中 idx_asg_course；排 deleted；按 due_at 升序，到期提示入口）。
pub async fn list_assignments_by_course<'e, E>(
    executor: E,
    course_id: &str,
) -> Result<Vec<AssignmentRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    const SQL: &str = "SELECT id, course_id, lesson_id, title, description, submission_type, \
         due_at, max_score, allow_late, server_rev, deleted, deleted_at \
         FROM assignment WHERE course_id = ? AND deleted = 0 ORDER BY due_at";
    let rows: Vec<AssignmentRow> = sqlx::query_as(SQL)
        .bind(course_id)
        .fetch_all(executor)
        .await?;
    Ok(rows)
}

/// 本地 tombstone（仅命中存活行；幂等，重复删返 0）。
pub async fn tombstone_assignment<'e, E>(executor: E, id: &str) -> Result<u64, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let res = sqlx::query(
        "UPDATE assignment SET deleted = 1, \
         deleted_at = strftime('%Y-%m-%dT%H:%M:%fZ','now'), \
         updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id = ? AND deleted = 0",
    )
    .bind(id)
    .execute(executor)
    .await?;
    Ok(res.rows_affected())
}

// ====== submission（LRN-E08；学员×作业的版本化提交；uk_sub 幂等锚） ======

/// submission 镜像行（created_at/updated_at 由 DB 自管，不入投影）。
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct SubmissionRow {
    pub id: String,
    pub assignment_id: String,
    pub enrollment_id: String,
    pub user_id: String,
    /// 版本号自增（uk_sub 成分；默认 1）。
    pub version: i64,
    pub content_text: Option<String>,
    /// 作业附件对象 key（I2 二进制走 S3）。
    pub file_key: Option<String>,
    pub url: Option<String>,
    /// draft|submitted|graded|returned（DB DEFAULT 'draft'）。
    pub status: String,
    pub submitted_at: Option<String>,
    pub score: Option<i64>,
    pub feedback: Option<String>,
    pub graded_by: Option<String>,
    pub graded_at: Option<String>,
    pub server_rev: i64,
}

const SUB_HEAD: &str = "INSERT INTO submission(id, assignment_id, enrollment_id, user_id, \
     version, content_text, file_key, url, status, submitted_at, score, feedback, \
     graded_by, graded_at, server_rev, updated_at) VALUES";

/// 单行 15 个业务列占位（updated_at 走 strftime TXT_NOW）；按行数重复生成，绝不拼值。
const SUB_ROW: &str = "(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?, strftime('%Y-%m-%dT%H:%M:%fZ','now'))";

const SUB_TAIL: &str = " \
     ON CONFLICT(id) DO UPDATE SET \
     assignment_id = excluded.assignment_id, enrollment_id = excluded.enrollment_id, \
     user_id = excluded.user_id, version = excluded.version, \
     content_text = excluded.content_text, file_key = excluded.file_key, url = excluded.url, \
     status = excluded.status, submitted_at = excluded.submitted_at, \
     score = excluded.score, feedback = excluded.feedback, graded_by = excluded.graded_by, \
     graded_at = excluded.graded_at, server_rev = excluded.server_rev, \
     updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now')";

/// 整批镜像 upsert（服务端刷新语义，created_at 不动，二次执行幂等）。
pub async fn upsert_submissions<'e, E>(
    executor: E,
    rows: &[SubmissionRow],
) -> Result<u64, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    if rows.is_empty() {
        return Ok(0);
    }
    let mut sql = String::from(SUB_HEAD);
    sql.push(' ');
    sql.push_str(SUB_ROW);
    for _ in 1..rows.len() {
        sql.push(',');
        sql.push_str(SUB_ROW);
    }
    sql.push_str(SUB_TAIL);
    let mut q = sqlx::query(&sql);
    for r in rows {
        q = q
            .bind(&r.id)
            .bind(&r.assignment_id)
            .bind(&r.enrollment_id)
            .bind(&r.user_id)
            .bind(r.version)
            .bind(r.content_text.as_deref())
            .bind(r.file_key.as_deref())
            .bind(r.url.as_deref())
            .bind(&r.status)
            .bind(r.submitted_at.as_deref())
            .bind(r.score)
            .bind(r.feedback.as_deref())
            .bind(r.graded_by.as_deref())
            .bind(r.graded_at.as_deref())
            .bind(r.server_rev);
    }
    let res = q.execute(executor).await?;
    Ok(res.rows_affected())
}

/// 全列回读（单 id；不存在返 None）。
pub async fn get_submission<'e, E>(
    executor: E,
    id: &str,
) -> Result<Option<SubmissionRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    const SQL: &str = "SELECT id, assignment_id, enrollment_id, user_id, version, content_text, \
         file_key, url, status, submitted_at, score, feedback, graded_by, graded_at, server_rev \
         FROM submission WHERE id = ?";
    let row: Option<SubmissionRow> = sqlx::query_as(SQL)
        .bind(id)
        .fetch_optional(executor)
        .await?;
    Ok(row)
}

/// 作业提交历史（按 version 升序；同作业多版本取最新=列表末位）。
pub async fn list_submissions_by_assignment<'e, E>(
    executor: E,
    assignment_id: &str,
) -> Result<Vec<SubmissionRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    const SQL: &str = "SELECT id, assignment_id, enrollment_id, user_id, version, content_text, \
         file_key, url, status, submitted_at, score, feedback, graded_by, graded_at, server_rev \
         FROM submission WHERE assignment_id = ? ORDER BY version";
    let rows: Vec<SubmissionRow> = sqlx::query_as(SQL)
        .bind(assignment_id)
        .fetch_all(executor)
        .await?;
    Ok(rows)
}

/// 我的作业（命中 idx_sub_user；按 updated_at 倒序）。
pub async fn list_submissions_by_user<'e, E>(
    executor: E,
    user_id: &str,
) -> Result<Vec<SubmissionRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    const SQL: &str = "SELECT id, assignment_id, enrollment_id, user_id, version, content_text, \
         file_key, url, status, submitted_at, score, feedback, graded_by, graded_at, server_rev \
         FROM submission WHERE user_id = ? ORDER BY updated_at DESC";
    let rows: Vec<SubmissionRow> = sqlx::query_as(SQL)
        .bind(user_id)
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

    fn asg(id: &str, due: &str, deleted: bool) -> AssignmentRow {
        AssignmentRow {
            id: id.into(),
            course_id: "c1".into(),
            lesson_id: Some("l1".into()),
            title: format!("作业{id}"),
            description: None,
            submission_type: "file".into(),
            due_at: Some(due.into()),
            max_score: Some(100),
            allow_late: true,
            server_rev: 0,
            deleted,
            deleted_at: None,
        }
    }

    fn sub(id: &str, assignment_id: &str, version: i64) -> SubmissionRow {
        SubmissionRow {
            id: id.into(),
            assignment_id: assignment_id.into(),
            enrollment_id: "e1".into(),
            user_id: "u1".into(),
            version,
            content_text: Some("本地草稿".into()),
            file_key: Some(format!("learn/sub-{id}.pdf")),
            url: None,
            status: if version == 1 { "draft" } else { "submitted" }.into(),
            submitted_at: None,
            score: None,
            feedback: None,
            graded_by: None,
            graded_at: None,
            server_rev: 0,
        }
    }

    /// assignment upsert + 课程列表按 due_at 升序 + tombstone 收敛。
    #[tokio::test]
    async fn assignment_upsert_and_due_order() {
        let pool = pool().await;
        let rows = vec![
            asg("a2", "2026-12-01T00:00:00.000Z", false),
            asg("a1", "2026-11-20T00:00:00.000Z", false),
            asg("a9", "2026-11-10T00:00:00.000Z", true),
        ];
        assert_eq!(upsert_assignments(&pool, &rows).await.unwrap(), 3);
        assert_eq!(upsert_assignments(&pool, &rows).await.unwrap(), 3);
        let read = get_assignment(&pool, "a2").await.unwrap().expect("应读到");
        assert_eq!(read, rows[0]);
        // 按 due_at 升序；tombstone 的 a9 不入列。
        let listed = list_assignments_by_course(&pool, "c1").await.unwrap();
        assert_eq!(
            listed.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(),
            vec!["a1", "a2"]
        );
        assert_eq!(tombstone_assignment(&pool, "a1").await.unwrap(), 1);
        assert_eq!(
            list_assignments_by_course(&pool, "c1").await.unwrap().len(),
            1
        );
        assert_eq!(tombstone_assignment(&pool, "a1").await.unwrap(), 0);
        assert!(list_assignments_by_course(&pool, "ghost")
            .await
            .unwrap()
            .is_empty());
        assert_eq!(upsert_assignments(&pool, &[]).await.unwrap(), 0);
    }

    /// submission：version 历史升序 + uk_sub 同版本拒收异 id + 我的作业列表。
    #[tokio::test]
    async fn submission_versions_and_unique_conflict() {
        let pool = pool().await;
        let rows = vec![sub("s2", "a1", 2), sub("s1", "a1", 1), sub("s3", "a2", 1)];
        assert_eq!(upsert_submissions(&pool, &rows).await.unwrap(), 3);
        assert_eq!(upsert_submissions(&pool, &rows).await.unwrap(), 3);
        let history = list_submissions_by_assignment(&pool, "a1").await.unwrap();
        assert_eq!(
            history.iter().map(|s| s.version).collect::<Vec<_>>(),
            vec![1, 2],
            "按 version 升序"
        );
        // 异 id 同 (assignment_id, user_id, version)：uk_sub 拒收（版本位占用）。
        assert!(upsert_submissions(&pool, &[sub("s9", "a1", 1)])
            .await
            .is_err());
        // 同 id 同 version 重提=幂等（内容覆写）。
        let mut rev = sub("s1", "a1", 1);
        rev.status = "submitted".into();
        assert_eq!(upsert_submissions(&pool, &[rev]).await.unwrap(), 1);
        let back = get_submission(&pool, "s1").await.unwrap().unwrap();
        assert_eq!(back.status, "submitted");
        // 我的作业：u1 三条（batch upsert 同毫秒 updated_at，按 id 稳定兜底）。
        let mine = list_submissions_by_user(&pool, "u1").await.unwrap();
        assert_eq!(mine.len(), 3);
        assert!(list_submissions_by_user(&pool, "ghost")
            .await
            .unwrap()
            .is_empty());
        assert_eq!(upsert_submissions(&pool, &[]).await.unwrap(), 0);
    }
}

//! 报名与进度组三表仓储（03 卷 §4.6，迁移 0010）：enrollment / lesson_progress / course_member。
//! enrollment=镜像+双向（LWW 可冲突实体，uk_enroll 幂等锚）；progress_percent=派生列不同步（§L2.2）。
//! lesson_progress=镜像+双向（可冲突实体，uk_lp 幂等锚）；dirty=本地待推标记（与 sync_outbox 追加
//! 同事务写，行删后清零；P1）——本层提供单函数 clear_dirty，与 outbox 的同事务组合由调用方编排。
//! course_member=镜像+push(owner)（LRN-E17；成员=可见性、与报名分层；status 含 removed 软退出）。
//! 全部函数泛型 Executor：调用方可传 &pool 或 &mut tx，兑现 P1 同库同事务红线。

// ====== enrollment（LRN-E05；用户×课程参与关系） ======

/// enrollment 镜像行（created_at/updated_at 由 DB 自管，不入投影）。
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct EnrollmentRow {
    pub id: String,
    pub course_id: String,
    pub user_id: String,
    /// active|completed|dropped（DB DEFAULT 'active'）。
    pub status: String,
    /// **派生值**（completed_required/total_required）：本地按 lesson_progress 计算回写，不同步（§L2.2）。
    pub progress_percent: i64,
    pub last_lesson_id: Option<String>,
    pub enrolled_at: Option<String>,
    pub completed_at: Option<String>,
    pub server_rev: i64,
}

const ENROLL_HEAD: &str = "INSERT INTO enrollment(id, course_id, user_id, status, \
     progress_percent, last_lesson_id, enrolled_at, completed_at, server_rev, \
     updated_at) VALUES";

/// 单行 9 个业务列占位（updated_at 走 strftime TXT_NOW）；按行数重复生成，绝不拼值。
const ENROLL_ROW: &str = "(?,?,?,?,?,?,?,?,?, strftime('%Y-%m-%dT%H:%M:%fZ','now'))";

const ENROLL_TAIL: &str = " \
     ON CONFLICT(id) DO UPDATE SET \
     course_id = excluded.course_id, user_id = excluded.user_id, \
     status = excluded.status, progress_percent = excluded.progress_percent, \
     last_lesson_id = excluded.last_lesson_id, enrolled_at = excluded.enrolled_at, \
     completed_at = excluded.completed_at, server_rev = excluded.server_rev, \
     updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now')";

/// 整批镜像 upsert（服务端刷新语义，created_at 不动，二次执行幂等）。
pub async fn upsert_enrollments<'e, E>(
    executor: E,
    rows: &[EnrollmentRow],
) -> Result<u64, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    if rows.is_empty() {
        return Ok(0);
    }
    let mut sql = String::from(ENROLL_HEAD);
    sql.push(' ');
    sql.push_str(ENROLL_ROW);
    for _ in 1..rows.len() {
        sql.push(',');
        sql.push_str(ENROLL_ROW);
    }
    sql.push_str(ENROLL_TAIL);
    let mut q = sqlx::query(&sql);
    for r in rows {
        q = q
            .bind(&r.id)
            .bind(&r.course_id)
            .bind(&r.user_id)
            .bind(&r.status)
            .bind(r.progress_percent)
            .bind(r.last_lesson_id.as_deref())
            .bind(r.enrolled_at.as_deref())
            .bind(r.completed_at.as_deref())
            .bind(r.server_rev);
    }
    let res = q.execute(executor).await?;
    Ok(res.rows_affected())
}

/// 全列回读（单 id；不存在返 None）。
pub async fn get_enrollment<'e, E>(
    executor: E,
    id: &str,
) -> Result<Option<EnrollmentRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    const SQL: &str = "SELECT id, course_id, user_id, status, progress_percent, last_lesson_id, \
         enrolled_at, completed_at, server_rev FROM enrollment WHERE id = ?";
    let row: Option<EnrollmentRow> = sqlx::query_as(SQL)
        .bind(id)
        .fetch_optional(executor)
        .await?;
    Ok(row)
}

/// 我的报名（命中 idx_enroll_user；updated_at 倒序）。
pub async fn list_enrollments_by_user<'e, E>(
    executor: E,
    user_id: &str,
) -> Result<Vec<EnrollmentRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    const SQL: &str = "SELECT id, course_id, user_id, status, progress_percent, last_lesson_id, \
         enrolled_at, completed_at, server_rev FROM enrollment \
         WHERE user_id = ? ORDER BY updated_at DESC";
    let rows: Vec<EnrollmentRow> = sqlx::query_as(SQL)
        .bind(user_id)
        .fetch_all(executor)
        .await?;
    Ok(rows)
}

/// 课程报名册（按 course_id 过滤；updated_at 倒序）。
pub async fn list_enrollments_by_course<'e, E>(
    executor: E,
    course_id: &str,
) -> Result<Vec<EnrollmentRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    const SQL: &str = "SELECT id, course_id, user_id, status, progress_percent, last_lesson_id, \
         enrolled_at, completed_at, server_rev FROM enrollment \
         WHERE course_id = ? ORDER BY updated_at DESC";
    let rows: Vec<EnrollmentRow> = sqlx::query_as(SQL)
        .bind(course_id)
        .fetch_all(executor)
        .await?;
    Ok(rows)
}

// ====== lesson_progress（LRN-E06；报名×课时完成态与位置；可冲突实体） ======

/// lesson_progress 镜像行（created_at/updated_at 由 DB 自管，不入投影）。
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct LessonProgressRow {
    pub id: String,
    pub enrollment_id: String,
    pub lesson_id: String,
    /// not_started|in_progress|completed（DB DEFAULT 'not_started'）。
    pub status: String,
    pub progress_percent: i64,
    /// 播放位/阅读位/页码串（目标域单写者：learn 不写 book/media 进度，§L7）。
    pub position_str: Option<String>,
    pub started_at: Option<String>,
    pub completed_at: Option<String>,
    pub server_rev: i64,
    /// 本地待 push 标记（与 outbox 追加同事务写，行删后清零；P1）。
    pub dirty: bool,
}

const LP_HEAD: &str = "INSERT INTO lesson_progress(id, enrollment_id, lesson_id, status, \
     progress_percent, position_str, started_at, completed_at, server_rev, dirty, \
     updated_at) VALUES";

/// 单行 10 个业务列占位（updated_at 走 strftime TXT_NOW）；按行数重复生成，绝不拼值。
const LP_ROW: &str = "(?,?,?,?,?,?,?,?,?,?, strftime('%Y-%m-%dT%H:%M:%fZ','now'))";

const LP_TAIL: &str = " \
     ON CONFLICT(id) DO UPDATE SET \
     enrollment_id = excluded.enrollment_id, lesson_id = excluded.lesson_id, \
     status = excluded.status, progress_percent = excluded.progress_percent, \
     position_str = excluded.position_str, started_at = excluded.started_at, \
     completed_at = excluded.completed_at, server_rev = excluded.server_rev, \
     dirty = excluded.dirty, updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now')";

/// 整批镜像 upsert（服务端刷新语义，created_at 不动，二次执行幂等）。
pub async fn upsert_lesson_progress<'e, E>(
    executor: E,
    rows: &[LessonProgressRow],
) -> Result<u64, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    if rows.is_empty() {
        return Ok(0);
    }
    let mut sql = String::from(LP_HEAD);
    sql.push(' ');
    sql.push_str(LP_ROW);
    for _ in 1..rows.len() {
        sql.push(',');
        sql.push_str(LP_ROW);
    }
    sql.push_str(LP_TAIL);
    let mut q = sqlx::query(&sql);
    for r in rows {
        q = q
            .bind(&r.id)
            .bind(&r.enrollment_id)
            .bind(&r.lesson_id)
            .bind(&r.status)
            .bind(r.progress_percent)
            .bind(r.position_str.as_deref())
            .bind(r.started_at.as_deref())
            .bind(r.completed_at.as_deref())
            .bind(r.server_rev)
            .bind(r.dirty);
    }
    let res = q.execute(executor).await?;
    Ok(res.rows_affected())
}

/// 全列回读（单 id；不存在返 None）。
pub async fn get_lesson_progress<'e, E>(
    executor: E,
    id: &str,
) -> Result<Option<LessonProgressRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    const SQL: &str = "SELECT id, enrollment_id, lesson_id, status, progress_percent, \
         position_str, started_at, completed_at, server_rev, dirty \
         FROM lesson_progress WHERE id = ?";
    let row: Option<LessonProgressRow> = sqlx::query_as(SQL)
        .bind(id)
        .fetch_optional(executor)
        .await?;
    Ok(row)
}

/// 报名进度明细（按 enrollment_id 过滤；lesson_id 排序）。
pub async fn list_progress_by_enrollment<'e, E>(
    executor: E,
    enrollment_id: &str,
) -> Result<Vec<LessonProgressRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    const SQL: &str = "SELECT id, enrollment_id, lesson_id, status, progress_percent, \
         position_str, started_at, completed_at, server_rev, dirty \
         FROM lesson_progress WHERE enrollment_id = ? ORDER BY lesson_id";
    let rows: Vec<LessonProgressRow> = sqlx::query_as(SQL)
        .bind(enrollment_id)
        .fetch_all(executor)
        .await?;
    Ok(rows)
}

/// 待推扫描（命中 idx_lp_dirty 部分索引：dirty=1 只扫待推行；重连补推的输入清单；按 id 升序）。
pub async fn list_dirty_progress<'e, E>(
    executor: E,
    limit: i64,
) -> Result<Vec<LessonProgressRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    const SQL: &str = "SELECT id, enrollment_id, lesson_id, status, progress_percent, \
         position_str, started_at, completed_at, server_rev, dirty \
         FROM lesson_progress WHERE dirty = 1 ORDER BY id LIMIT ?";
    let rows: Vec<LessonProgressRow> = sqlx::query_as(SQL).bind(limit).fetch_all(executor).await?;
    Ok(rows)
}

/// 清待推标记（outbox 追加成功后同事务调用；P1 行删后清零；不存在返 0 行；幂等）。
pub async fn clear_dirty<'e, E>(executor: E, id: &str) -> Result<u64, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let res = sqlx::query(
        "UPDATE lesson_progress SET dirty = 0, \
         updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id = ? AND dirty = 1",
    )
    .bind(id)
    .execute(executor)
    .await?;
    Ok(res.rows_affected())
}

// ====== course_member（LRN-E17；课程成员=可见性，与报名分层） ======

/// course_member 镜像行（created_at/updated_at 由 DB 自管，不入投影）。
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct CourseMemberRow {
    pub id: String,
    pub course_id: String,
    pub user_id: String,
    /// owner|teacher|student（DB CHECK 闭集）。
    pub role: String,
    /// invited|active|removed（DB DEFAULT 'invited'）。
    pub status: String,
    pub server_rev: i64,
}

const CM_HEAD: &str = "INSERT INTO course_member(id, course_id, user_id, role, status, \
     server_rev, updated_at) VALUES";

/// 单行 6 个业务列占位（updated_at 走 strftime TXT_NOW）；按行数重复生成，绝不拼值。
const CM_ROW: &str = "(?,?,?,?,?,?, strftime('%Y-%m-%dT%H:%M:%fZ','now'))";

const CM_TAIL: &str = " \
     ON CONFLICT(id) DO UPDATE SET \
     course_id = excluded.course_id, user_id = excluded.user_id, \
     role = excluded.role, status = excluded.status, server_rev = excluded.server_rev, \
     updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now')";

/// 整批镜像 upsert（服务端刷新语义，created_at 不动，二次执行幂等）。
pub async fn upsert_course_members<'e, E>(
    executor: E,
    rows: &[CourseMemberRow],
) -> Result<u64, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    if rows.is_empty() {
        return Ok(0);
    }
    let mut sql = String::from(CM_HEAD);
    sql.push(' ');
    sql.push_str(CM_ROW);
    for _ in 1..rows.len() {
        sql.push(',');
        sql.push_str(CM_ROW);
    }
    sql.push_str(CM_TAIL);
    let mut q = sqlx::query(&sql);
    for r in rows {
        q = q
            .bind(&r.id)
            .bind(&r.course_id)
            .bind(&r.user_id)
            .bind(&r.role)
            .bind(&r.status)
            .bind(r.server_rev);
    }
    let res = q.execute(executor).await?;
    Ok(res.rows_affected())
}

/// 全列回读（单 id；不存在返 None）。
pub async fn get_course_member<'e, E>(
    executor: E,
    id: &str,
) -> Result<Option<CourseMemberRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    const SQL: &str = "SELECT id, course_id, user_id, role, status, server_rev \
         FROM course_member WHERE id = ?";
    let row: Option<CourseMemberRow> = sqlx::query_as(SQL)
        .bind(id)
        .fetch_optional(executor)
        .await?;
    Ok(row)
}

/// 课程成员册（按 course_id 过滤；显式错开 updated_at 后按 updated_at 倒序）。
pub async fn list_members_by_course<'e, E>(
    executor: E,
    course_id: &str,
) -> Result<Vec<CourseMemberRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    const SQL: &str = "SELECT id, course_id, user_id, role, status, server_rev \
         FROM course_member WHERE course_id = ? ORDER BY updated_at DESC";
    let rows: Vec<CourseMemberRow> = sqlx::query_as(SQL)
        .bind(course_id)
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

    fn enroll(id: &str, course_id: &str, user_id: &str) -> EnrollmentRow {
        EnrollmentRow {
            id: id.into(),
            course_id: course_id.into(),
            user_id: user_id.into(),
            status: "active".into(),
            progress_percent: 0,
            last_lesson_id: None,
            enrolled_at: Some("2026-11-01T00:00:00.000Z".into()),
            completed_at: None,
            server_rev: 0,
        }
    }

    fn lp(id: &str, enrollment_id: &str, lesson_id: &str, dirty: bool) -> LessonProgressRow {
        LessonProgressRow {
            id: id.into(),
            enrollment_id: enrollment_id.into(),
            lesson_id: lesson_id.into(),
            status: "in_progress".into(),
            progress_percent: 50,
            position_str: Some("00:12:30".into()),
            started_at: Some("2026-11-02T00:00:00.000Z".into()),
            completed_at: None,
            server_rev: 0,
            dirty,
        }
    }

    fn cm(id: &str, course_id: &str, user_id: &str) -> CourseMemberRow {
        CourseMemberRow {
            id: id.into(),
            course_id: course_id.into(),
            user_id: user_id.into(),
            role: "student".into(),
            status: "active".into(),
            server_rev: 0,
        }
    }

    /// enrollment upsert roundtrip + 双列表 + uk_enroll 自然唯一键拒收异 id 同报名。
    #[tokio::test]
    async fn enrollment_upsert_and_unique_conflict() {
        let pool = pool().await;
        let rows = vec![
            enroll("e1", "c1", "u1"),
            enroll("e2", "c1", "u2"),
            enroll("e3", "c2", "u1"),
        ];
        assert_eq!(upsert_enrollments(&pool, &rows).await.unwrap(), 3);
        assert_eq!(upsert_enrollments(&pool, &rows).await.unwrap(), 3);
        let read = get_enrollment(&pool, "e1").await.unwrap().expect("应读到");
        assert_eq!(read, rows[0]);
        // 异 id 同 (course_id, user_id)：uk_enroll 拒收。
        assert!(upsert_enrollments(&pool, &[enroll("e9", "c1", "u1")])
            .await
            .is_err());
        // by_user/by_course 双列表。
        assert_eq!(
            list_enrollments_by_user(&pool, "u1").await.unwrap().len(),
            2
        );
        assert_eq!(
            list_enrollments_by_course(&pool, "c1").await.unwrap().len(),
            2
        );
        assert!(list_enrollments_by_user(&pool, "ghost")
            .await
            .unwrap()
            .is_empty());
        assert_eq!(upsert_enrollments(&pool, &[]).await.unwrap(), 0);
    }

    /// lesson_progress：dirty 待推扫描 + clear_dirty 清零 + uk_lp 拒收。
    #[tokio::test]
    async fn lesson_progress_dirty_lifecycle() {
        let pool = pool().await;
        let rows = vec![
            lp("p1", "e1", "l1", true),
            lp("p2", "e1", "l2", false),
            lp("p3", "e2", "l1", true),
        ];
        assert_eq!(upsert_lesson_progress(&pool, &rows).await.unwrap(), 3);
        assert_eq!(upsert_lesson_progress(&pool, &rows).await.unwrap(), 3);
        // 异 id 同 (enrollment_id, lesson_id)：uk_lp 拒收。
        assert!(
            upsert_lesson_progress(&pool, &[lp("p9", "e1", "l1", false)])
                .await
                .is_err()
        );
        // 待推扫描只含 dirty=1 行，按 id 升序；limit 截断。
        let dirty = list_dirty_progress(&pool, 10).await.unwrap();
        assert_eq!(
            dirty.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(),
            vec!["p1", "p3"]
        );
        assert_eq!(list_dirty_progress(&pool, 1).await.unwrap().len(), 1);
        // clear_dirty：p1 清零后待推清单只剩 p3；重复清返 0（幂等）。
        assert_eq!(clear_dirty(&pool, "p1").await.unwrap(), 1);
        assert_eq!(clear_dirty(&pool, "p1").await.unwrap(), 0);
        let after = list_dirty_progress(&pool, 10).await.unwrap();
        assert_eq!(after.len(), 1);
        assert_eq!(after[0].id, "p3");
        assert!(!after.iter().any(|p| p.id == "p1"));
        assert_eq!(clear_dirty(&pool, "ghost").await.unwrap(), 0);
        // upsert 携带 dirty=1 可再次置位（本地写入口）。
        let mut re = lp("p1", "e1", "l1", true);
        re.position_str = Some("00:30:00".into());
        assert_eq!(upsert_lesson_progress(&pool, &[re]).await.unwrap(), 1);
        assert_eq!(list_dirty_progress(&pool, 10).await.unwrap().len(), 2);
    }

    /// course_member upsert + 课程成员册 + uk_cm 拒收 + status 含 removed 软退出。
    #[tokio::test]
    async fn course_member_upsert_and_roster() {
        let pool = pool().await;
        let rows = vec![
            cm("m2", "c1", "u2"),
            cm("m1", "c1", "u1"),
            cm("m3", "c2", "u1"),
        ];
        assert_eq!(upsert_course_members(&pool, &rows).await.unwrap(), 3);
        assert_eq!(upsert_course_members(&pool, &rows).await.unwrap(), 3);
        let read = get_course_member(&pool, "m1")
            .await
            .unwrap()
            .expect("应读到");
        assert_eq!(read.role, "student");
        // 异 id 同 (course_id, user_id)：uk_cm 拒收。
        assert!(upsert_course_members(&pool, &[cm("m9", "c1", "u1")])
            .await
            .is_err());
        assert_eq!(list_members_by_course(&pool, "c1").await.unwrap().len(), 2);
        assert!(list_members_by_course(&pool, "ghost")
            .await
            .unwrap()
            .is_empty());
        // removed 软退出（无 tombstone 列；镜像 upsert 状态收敛）。
        let mut removed = cm("m1", "c1", "u1");
        removed.status = "removed".into();
        upsert_course_members(&pool, &[removed]).await.unwrap();
        let back = get_course_member(&pool, "m1").await.unwrap().unwrap();
        assert_eq!(back.status, "removed");
        assert_eq!(upsert_course_members(&pool, &[]).await.unwrap(), 0);
    }
}

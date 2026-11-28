//! LMS 内容链四表仓储（03 卷 §4.6，迁移 0010）：course/chapter/lesson/lesson_resource。
//! 定位=镜像（只拉：T-LEARN-05 服务端先行 → v1 只拉不写、不进 outbox）；服务端 MySQL+S3=唯一真相。
//! 只存 object_key/thumb key（I2 二进制走 S3）；lesson_resource 只存 resource_ref 不复制内容（不变式①），
//! 跨库引用带库别名 learn.course（本 crate 内不跨库）；server_rev/server_updated_at=对账预留（当前恒 0/NULL，
//! 禁写假值 D-LEARN-03/G10）；created_at/updated_at/last_pull_at 由 DB DEFAULT TXT_NOW/镜像刷新自管。
//! upsert=整批单语句多行 INSERT（常量拼头+逐行占位，绝不拼值）；ON CONFLICT(id) 为幂等锚，
//! 自然唯一键（uk_chapter_sort/uk_lesson_chapter/uk_res_lesson，WHERE deleted=0）冲突由 DB 拒收。
//! 全部函数泛型 Executor：调用方可传 &pool 或 &mut tx，兑现 P1 同库同事务红线。

// ====== course（LRN-E01；owner 单写、成员侧只读） ======

/// course 镜像行（created_at/updated_at/last_pull_at 由 DB 自管，不入投影）。
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct CourseRow {
    pub id: String,
    /// owner_user_id（列名统一 §4 全域口径）。
    pub user_id: String,
    pub title: String,
    pub subtitle: Option<String>,
    pub description: Option<String>,
    /// 封面对象 key；二进制走 S3（I2），缩略图复用 vision 512M 档。
    pub cover_key: Option<String>,
    pub subject: Option<String>,
    /// LEARN-G18 kid 横切（COM-12 钩子 M 期接线）。
    pub grade_level: Option<String>,
    pub status: String,
    pub visibility: String,
    pub estimated_minutes: Option<i64>,
    pub published_at: Option<String>,
    /// 对账预留：V2 草案含 rev；当前恒 0（不写假值，G10）。
    pub server_rev: i64,
    /// 对账预留：V2 草案含 updated_at；NULL=未对齐。
    pub server_updated_at: Option<String>,
    /// 本地 tombstone（服务端软删 30 天，§L2.1）。
    pub deleted: bool,
    pub deleted_at: Option<String>,
}

const COURSE_HEAD: &str = "INSERT INTO course( \
     id, user_id, title, subtitle, description, cover_key, subject, grade_level, \
     status, visibility, estimated_minutes, published_at, server_rev, server_updated_at, \
     deleted, deleted_at, last_pull_at, updated_at) VALUES";

/// 单行 16 个业务列占位（last_pull_at/updated_at 走 strftime TXT_NOW）；按行数重复生成，绝不拼值。
const COURSE_ROW: &str =
    "(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?, strftime('%Y-%m-%dT%H:%M:%fZ','now'), strftime('%Y-%m-%dT%H:%M:%fZ','now'))";

const COURSE_TAIL: &str = " \
     ON CONFLICT(id) DO UPDATE SET \
     user_id = excluded.user_id, title = excluded.title, subtitle = excluded.subtitle, \
     description = excluded.description, cover_key = excluded.cover_key, \
     subject = excluded.subject, grade_level = excluded.grade_level, \
     status = excluded.status, visibility = excluded.visibility, \
     estimated_minutes = excluded.estimated_minutes, published_at = excluded.published_at, \
     server_rev = excluded.server_rev, server_updated_at = excluded.server_updated_at, \
     deleted = excluded.deleted, deleted_at = excluded.deleted_at, \
     last_pull_at = strftime('%Y-%m-%dT%H:%M:%fZ','now'), \
     updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now')";

/// 整批镜像 upsert（服务端刷新语义，created_at 不动，二次执行幂等）。
/// 单语句多行 INSERT：整批一次 execute（&SqlitePool 与 &mut tx 均可传入）。
pub async fn upsert_courses<'e, E>(executor: E, rows: &[CourseRow]) -> Result<u64, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    if rows.is_empty() {
        return Ok(0);
    }
    let mut sql = String::from(COURSE_HEAD);
    sql.push(' ');
    sql.push_str(COURSE_ROW);
    for _ in 1..rows.len() {
        sql.push(',');
        sql.push_str(COURSE_ROW);
    }
    sql.push_str(COURSE_TAIL);
    let mut q = sqlx::query(&sql);
    for r in rows {
        q = q
            .bind(&r.id)
            .bind(&r.user_id)
            .bind(&r.title)
            .bind(r.subtitle.as_deref())
            .bind(r.description.as_deref())
            .bind(r.cover_key.as_deref())
            .bind(r.subject.as_deref())
            .bind(r.grade_level.as_deref())
            .bind(&r.status)
            .bind(&r.visibility)
            .bind(r.estimated_minutes)
            .bind(r.published_at.as_deref())
            .bind(r.server_rev)
            .bind(r.server_updated_at.as_deref())
            .bind(r.deleted)
            .bind(r.deleted_at.as_deref());
    }
    let res = q.execute(executor).await?;
    Ok(res.rows_affected())
}

/// 全列回读（单 id：「读原行→改字段→upsert 回写」流程的取行口；不存在返 None）。
pub async fn get_course<'e, E>(executor: E, id: &str) -> Result<Option<CourseRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    const SQL: &str = "SELECT id, user_id, title, subtitle, description, cover_key, subject, \
         grade_level, status, visibility, estimated_minutes, published_at, server_rev, \
         server_updated_at, deleted, deleted_at FROM course WHERE id = ?";
    let row: Option<CourseRow> = sqlx::query_as(SQL)
        .bind(id)
        .fetch_optional(executor)
        .await?;
    Ok(row)
}

/// 我的课程（命中 idx_course_owner；排 deleted；updated_at 倒序）。
pub async fn list_courses_by_user<'e, E>(
    executor: E,
    user_id: &str,
) -> Result<Vec<CourseRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    const SQL: &str = "SELECT id, user_id, title, subtitle, description, cover_key, subject, \
         grade_level, status, visibility, estimated_minutes, published_at, server_rev, \
         server_updated_at, deleted, deleted_at FROM course \
         WHERE user_id = ? AND deleted = 0 ORDER BY updated_at DESC";
    let rows: Vec<CourseRow> = sqlx::query_as(SQL)
        .bind(user_id)
        .fetch_all(executor)
        .await?;
    Ok(rows)
}

/// 本地 tombstone（deleted=1 + deleted_at=now；仅命中存活行，重复删返 0；幂等）。
/// 服务端 DELETE 为硬删场景下仅 UI 层兜底（不做「可恢复」假闭环，D-LEARN-03）。
pub async fn tombstone_course<'e, E>(executor: E, id: &str) -> Result<u64, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let res = sqlx::query(
        "UPDATE course SET deleted = 1, deleted_at = strftime('%Y-%m-%dT%H:%M:%fZ','now'), \
         updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id = ? AND deleted = 0",
    )
    .bind(id)
    .execute(executor)
    .await?;
    Ok(res.rows_affected())
}

// ====== chapter（LRN-E02；课程内一级分组定序；uk_chapter_sort 幂等锚） ======

/// chapter 镜像行（时间列 DB 自管，不入投影）。
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct ChapterRow {
    pub id: String,
    pub course_id: String,
    pub title: String,
    pub description: Option<String>,
    pub sort_index: i64,
    pub server_rev: i64,
    pub deleted: bool,
    pub deleted_at: Option<String>,
}

const CHAPTER_HEAD: &str =
    "INSERT INTO chapter(id, course_id, title, description, sort_index, server_rev, \
     deleted, deleted_at, updated_at) VALUES";

/// 单行 10 个业务列占位（updated_at 走 strftime TXT_NOW）；按行数重复生成，绝不拼值。
const CHAPTER_ROW: &str = "(?,?,?,?,?,?,?,?, strftime('%Y-%m-%dT%H:%M:%fZ','now'))";

const CHAPTER_TAIL: &str = " \
     ON CONFLICT(id) DO UPDATE SET \
     course_id = excluded.course_id, title = excluded.title, \
     description = excluded.description, sort_index = excluded.sort_index, \
     server_rev = excluded.server_rev, deleted = excluded.deleted, \
     deleted_at = excluded.deleted_at, updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now')";

/// 整批镜像 upsert（服务端刷新语义，二次执行幂等）。
pub async fn upsert_chapters<'e, E>(executor: E, rows: &[ChapterRow]) -> Result<u64, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    if rows.is_empty() {
        return Ok(0);
    }
    let mut sql = String::from(CHAPTER_HEAD);
    sql.push(' ');
    sql.push_str(CHAPTER_ROW);
    for _ in 1..rows.len() {
        sql.push(',');
        sql.push_str(CHAPTER_ROW);
    }
    sql.push_str(CHAPTER_TAIL);
    let mut q = sqlx::query(&sql);
    for r in rows {
        q = q
            .bind(&r.id)
            .bind(&r.course_id)
            .bind(&r.title)
            .bind(r.description.as_deref())
            .bind(r.sort_index)
            .bind(r.server_rev)
            .bind(r.deleted)
            .bind(r.deleted_at.as_deref());
    }
    let res = q.execute(executor).await?;
    Ok(res.rows_affected())
}

/// 全列回读（单 id；不存在返 None）。
pub async fn get_chapter<'e, E>(executor: E, id: &str) -> Result<Option<ChapterRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    const SQL: &str = "SELECT id, course_id, title, description, sort_index, server_rev, \
         deleted, deleted_at FROM chapter WHERE id = ?";
    let row: Option<ChapterRow> = sqlx::query_as(SQL)
        .bind(id)
        .fetch_optional(executor)
        .await?;
    Ok(row)
}

/// 课程章节树（命中 idx_chapter_course；按 sort_index 升序，含 tombstone 行由调用方按 deleted 过滤）。
pub async fn list_chapters_by_course<'e, E>(
    executor: E,
    course_id: &str,
) -> Result<Vec<ChapterRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    const SQL: &str = "SELECT id, course_id, title, description, sort_index, server_rev, \
         deleted, deleted_at FROM chapter WHERE course_id = ? ORDER BY sort_index";
    let rows: Vec<ChapterRow> = sqlx::query_as(SQL)
        .bind(course_id)
        .fetch_all(executor)
        .await?;
    Ok(rows)
}

/// 本地 tombstone（仅命中存活行；幂等，重复删返 0）。
pub async fn tombstone_chapter<'e, E>(executor: E, id: &str) -> Result<u64, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let res = sqlx::query(
        "UPDATE chapter SET deleted = 1, deleted_at = strftime('%Y-%m-%dT%H:%M:%fZ','now'), \
         updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id = ? AND deleted = 0",
    )
    .bind(id)
    .execute(executor)
    .await?;
    Ok(res.rows_affected())
}

// ====== lesson（LRN-E03；kind 七值闭集；external 课时 0 资源不变式由调用方保证） ======

/// lesson 镜像行（时间列 DB 自管，不入投影）。
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct LessonRow {
    pub id: String,
    pub chapter_id: String,
    /// 冗余列（服务端草案同）：课程全部课时查询免 JOIN。
    pub course_id: String,
    pub title: String,
    /// reading|video|audio|quiz|assignment|exam|external（DB CHECK 闭集）。
    pub kind: String,
    pub sort_index: i64,
    pub duration_minutes: Option<i64>,
    pub required: bool,
    pub server_rev: i64,
    pub deleted: bool,
    pub deleted_at: Option<String>,
}

const LESSON_HEAD: &str = "INSERT INTO lesson(id, chapter_id, course_id, title, kind, \
     sort_index, duration_minutes, required, server_rev, deleted, deleted_at, updated_at) VALUES";

/// 单行 11 个业务列占位（updated_at 走 strftime TXT_NOW）；按行数重复生成，绝不拼值。
const LESSON_ROW: &str = "(?,?,?,?,?,?,?,?,?,?,?, strftime('%Y-%m-%dT%H:%M:%fZ','now'))";

const LESSON_TAIL: &str = " \
     ON CONFLICT(id) DO UPDATE SET \
     chapter_id = excluded.chapter_id, course_id = excluded.course_id, \
     title = excluded.title, kind = excluded.kind, sort_index = excluded.sort_index, \
     duration_minutes = excluded.duration_minutes, required = excluded.required, \
     server_rev = excluded.server_rev, deleted = excluded.deleted, \
     deleted_at = excluded.deleted_at, updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now')";

/// 整批镜像 upsert（服务端刷新语义，二次执行幂等）。
pub async fn upsert_lessons<'e, E>(executor: E, rows: &[LessonRow]) -> Result<u64, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    if rows.is_empty() {
        return Ok(0);
    }
    let mut sql = String::from(LESSON_HEAD);
    sql.push(' ');
    sql.push_str(LESSON_ROW);
    for _ in 1..rows.len() {
        sql.push(',');
        sql.push_str(LESSON_ROW);
    }
    sql.push_str(LESSON_TAIL);
    let mut q = sqlx::query(&sql);
    for r in rows {
        q = q
            .bind(&r.id)
            .bind(&r.chapter_id)
            .bind(&r.course_id)
            .bind(&r.title)
            .bind(&r.kind)
            .bind(r.sort_index)
            .bind(r.duration_minutes)
            .bind(r.required)
            .bind(r.server_rev)
            .bind(r.deleted)
            .bind(r.deleted_at.as_deref());
    }
    let res = q.execute(executor).await?;
    Ok(res.rows_affected())
}

/// 全列回读（单 id；不存在返 None）。
pub async fn get_lesson<'e, E>(executor: E, id: &str) -> Result<Option<LessonRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    const SQL: &str = "SELECT id, chapter_id, course_id, title, kind, sort_index, \
         duration_minutes, required, server_rev, deleted, deleted_at FROM lesson WHERE id = ?";
    let row: Option<LessonRow> = sqlx::query_as(SQL)
        .bind(id)
        .fetch_optional(executor)
        .await?;
    Ok(row)
}

/// 章节内课时（按 sort_index 升序；含 tombstone 行由调用方按 deleted 过滤）。
pub async fn list_lessons_by_chapter<'e, E>(
    executor: E,
    chapter_id: &str,
) -> Result<Vec<LessonRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    const SQL: &str = "SELECT id, chapter_id, course_id, title, kind, sort_index, \
         duration_minutes, required, server_rev, deleted, deleted_at FROM lesson \
         WHERE chapter_id = ? ORDER BY sort_index";
    let rows: Vec<LessonRow> = sqlx::query_as(SQL)
        .bind(chapter_id)
        .fetch_all(executor)
        .await?;
    Ok(rows)
}

/// 课程全部课时（命中 idx_lesson_course；排 deleted；进度分母/前置校验入口）。
pub async fn list_lessons_by_course<'e, E>(
    executor: E,
    course_id: &str,
) -> Result<Vec<LessonRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    const SQL: &str = "SELECT id, chapter_id, course_id, title, kind, sort_index, \
         duration_minutes, required, server_rev, deleted, deleted_at FROM lesson \
         WHERE course_id = ? AND deleted = 0 ORDER BY sort_index";
    let rows: Vec<LessonRow> = sqlx::query_as(SQL)
        .bind(course_id)
        .fetch_all(executor)
        .await?;
    Ok(rows)
}

/// 本地 tombstone（仅命中存活行；幂等，重复删返 0）。
pub async fn tombstone_lesson<'e, E>(executor: E, id: &str) -> Result<u64, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let res = sqlx::query(
        "UPDATE lesson SET deleted = 1, deleted_at = strftime('%Y-%m-%dT%H:%M:%fZ','now'), \
         updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id = ? AND deleted = 0",
    )
    .bind(id)
    .execute(executor)
    .await?;
    Ok(res.rows_affected())
}

// ====== lesson_resource（LRN-E04 跨域定位器：只存 ref 不复制内容，不变式①） ======

/// lesson_resource 镜像行（时间列 DB 自管，不入投影）。
/// 跨库引用口径：resource_domain 带库别名 learn.course 形式由调用方拼装域限定 key（本 crate 内不跨库）。
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct LessonResourceRow {
    pub id: String,
    pub lesson_id: String,
    /// media|vision|music|book|learn|office|external（DB CHECK 闭集）。
    pub resource_domain: String,
    /// 六域 item key / office block id / 外部 URL（只存 ref 不复制内容）。
    pub resource_ref: String,
    /// primary|supplementary|reference（DB DEFAULT 'primary'）。
    pub resource_role: String,
    pub sort_index: i64,
    pub note: Option<String>,
    pub server_rev: i64,
    pub deleted: bool,
    pub deleted_at: Option<String>,
}

const RES_HEAD: &str = "INSERT INTO lesson_resource(id, lesson_id, resource_domain, \
     resource_ref, resource_role, sort_index, note, server_rev, deleted, deleted_at, \
     updated_at) VALUES";

/// 单行 10 个业务列占位（updated_at 走 strftime TXT_NOW）；按行数重复生成，绝不拼值。
const RES_ROW: &str = "(?,?,?,?,?,?,?,?,?,?, strftime('%Y-%m-%dT%H:%M:%fZ','now'))";

const RES_TAIL: &str = " \
     ON CONFLICT(id) DO UPDATE SET \
     lesson_id = excluded.lesson_id, resource_domain = excluded.resource_domain, \
     resource_ref = excluded.resource_ref, resource_role = excluded.resource_role, \
     sort_index = excluded.sort_index, note = excluded.note, \
     server_rev = excluded.server_rev, deleted = excluded.deleted, \
     deleted_at = excluded.deleted_at, updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now')";

/// 整批镜像 upsert（服务端刷新语义，二次执行幂等）。
pub async fn upsert_lesson_resources<'e, E>(
    executor: E,
    rows: &[LessonResourceRow],
) -> Result<u64, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    if rows.is_empty() {
        return Ok(0);
    }
    let mut sql = String::from(RES_HEAD);
    sql.push(' ');
    sql.push_str(RES_ROW);
    for _ in 1..rows.len() {
        sql.push(',');
        sql.push_str(RES_ROW);
    }
    sql.push_str(RES_TAIL);
    let mut q = sqlx::query(&sql);
    for r in rows {
        q = q
            .bind(&r.id)
            .bind(&r.lesson_id)
            .bind(&r.resource_domain)
            .bind(&r.resource_ref)
            .bind(&r.resource_role)
            .bind(r.sort_index)
            .bind(r.note.as_deref())
            .bind(r.server_rev)
            .bind(r.deleted)
            .bind(r.deleted_at.as_deref());
    }
    let res = q.execute(executor).await?;
    Ok(res.rows_affected())
}

/// 全列回读（单 id；不存在返 None）。
pub async fn get_lesson_resource<'e, E>(
    executor: E,
    id: &str,
) -> Result<Option<LessonResourceRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    const SQL: &str = "SELECT id, lesson_id, resource_domain, resource_ref, resource_role, \
         sort_index, note, server_rev, deleted, deleted_at FROM lesson_resource WHERE id = ?";
    let row: Option<LessonResourceRow> = sqlx::query_as(SQL)
        .bind(id)
        .fetch_optional(executor)
        .await?;
    Ok(row)
}

/// 课时资源清单（按 sort_index 升序；排 deleted）。
pub async fn list_resources_by_lesson<'e, E>(
    executor: E,
    lesson_id: &str,
) -> Result<Vec<LessonResourceRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    const SQL: &str = "SELECT id, lesson_id, resource_domain, resource_ref, resource_role, \
         sort_index, note, server_rev, deleted, deleted_at FROM lesson_resource \
         WHERE lesson_id = ? AND deleted = 0 ORDER BY sort_index";
    let rows: Vec<LessonResourceRow> = sqlx::query_as(SQL)
        .bind(lesson_id)
        .fetch_all(executor)
        .await?;
    Ok(rows)
}

/// 反向解析（命中 idx_res_ref：课时跳转 NavStack，§L3.6 不经网络；含 tombstone 行）。
pub async fn list_resources_by_ref<'e, E>(
    executor: E,
    resource_domain: &str,
    resource_ref: &str,
) -> Result<Vec<LessonResourceRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    const SQL: &str = "SELECT id, lesson_id, resource_domain, resource_ref, resource_role, \
         sort_index, note, server_rev, deleted, deleted_at FROM lesson_resource \
         WHERE resource_domain = ? AND resource_ref = ? ORDER BY sort_index";
    let rows: Vec<LessonResourceRow> = sqlx::query_as(SQL)
        .bind(resource_domain)
        .bind(resource_ref)
        .fetch_all(executor)
        .await?;
    Ok(rows)
}

/// 本地 tombstone（仅命中存活行；幂等，重复删返 0）。
pub async fn tombstone_lesson_resource<'e, E>(executor: E, id: &str) -> Result<u64, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let res = sqlx::query(
        "UPDATE lesson_resource SET deleted = 1, \
         deleted_at = strftime('%Y-%m-%dT%H:%M:%fZ','now'), \
         updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id = ? AND deleted = 0",
    )
    .bind(id)
    .execute(executor)
    .await?;
    Ok(res.rows_affected())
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

    fn course(id: &str, deleted: bool) -> CourseRow {
        CourseRow {
            id: id.into(),
            user_id: "u1".into(),
            title: format!("课程{id}"),
            subtitle: None,
            description: Some("本地镜像（服务端 MySQL+S3=真相）".into()),
            cover_key: Some(format!("learn/cover-{id}.jpg")),
            subject: Some("数学".into()),
            grade_level: None,
            status: "published".into(),
            visibility: "private".into(),
            estimated_minutes: Some(120),
            published_at: Some("2026-11-01T00:00:00.000Z".into()),
            // 对账预留：镜像恒 0/NULL，禁写假值（D-LEARN-03/G10）。
            server_rev: 0,
            server_updated_at: None,
            deleted,
            deleted_at: None,
        }
    }

    fn chapter(id: &str, course_id: &str, sort: i64) -> ChapterRow {
        ChapterRow {
            id: id.into(),
            course_id: course_id.into(),
            title: format!("章节{id}"),
            description: None,
            sort_index: sort,
            server_rev: 0,
            deleted: false,
            deleted_at: None,
        }
    }

    fn lesson(id: &str, chapter_id: &str, course_id: &str, sort: i64) -> LessonRow {
        LessonRow {
            id: id.into(),
            chapter_id: chapter_id.into(),
            course_id: course_id.into(),
            title: format!("课时{id}"),
            kind: "reading".into(),
            sort_index: sort,
            duration_minutes: Some(15),
            required: true,
            server_rev: 0,
            deleted: false,
            deleted_at: None,
        }
    }

    fn resource(id: &str, lesson_id: &str, sort: i64) -> LessonResourceRow {
        LessonResourceRow {
            id: id.into(),
            lesson_id: lesson_id.into(),
            resource_domain: "vision".into(),
            resource_ref: format!("vision:{id}"),
            resource_role: "primary".into(),
            sort_index: sort,
            note: None,
            server_rev: 0,
            deleted: false,
            deleted_at: None,
        }
    }

    /// course upsert roundtrip：全列回读一致 + 二次幂等 + list_by_user 排 deleted。
    #[tokio::test]
    async fn course_upsert_roundtrip_and_tombstone() {
        let pool = pool().await;
        let rows = vec![course("c1", false), course("c2", false), course("c3", true)];
        assert_eq!(upsert_courses(&pool, &rows).await.unwrap(), 3);
        assert_eq!(upsert_courses(&pool, &rows).await.unwrap(), 3);
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM course")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(count, 3);
        let read = get_course(&pool, "c1").await.unwrap().expect("应读到");
        assert_eq!(read, rows[0], "全列回读应与写入行一致");
        assert!(get_course(&pool, "nope").await.unwrap().is_none());
        // 空批直接 0 不查库。
        assert_eq!(upsert_courses(&pool, &[]).await.unwrap(), 0);
        // list_by_user 排 deleted（c3 已 tombstone 不入列）。
        let live = list_courses_by_user(&pool, "u1").await.unwrap();
        assert_eq!(
            live.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(),
            vec!["c1", "c2"]
        );
        // tombstone c2 → 列表只剩 c1；重复 tombstone 返 0（幂等）。
        assert_eq!(tombstone_course(&pool, "c2").await.unwrap(), 1);
        let after = list_courses_by_user(&pool, "u1").await.unwrap();
        assert_eq!(after.len(), 1);
        assert_eq!(after[0].id, "c1");
        let dead = get_course(&pool, "c2").await.unwrap().unwrap();
        assert!(dead.deleted && dead.deleted_at.is_some());
        assert_eq!(tombstone_course(&pool, "c2").await.unwrap(), 0);
        assert_eq!(tombstone_course(&pool, "ghost").await.unwrap(), 0);
    }

    /// chapter upsert：sort 保序 + 二次幂等 + uk_chapter_sort 自然唯一键拒收异 id 同行位。
    #[tokio::test]
    async fn chapter_upsert_sort_and_unique_conflict() {
        let pool = pool().await;
        let rows = vec![chapter("ch2", "c1", 20), chapter("ch1", "c1", 10)];
        assert_eq!(upsert_chapters(&pool, &rows).await.unwrap(), 2);
        assert_eq!(upsert_chapters(&pool, &rows).await.unwrap(), 2);
        let listed = list_chapters_by_course(&pool, "c1").await.unwrap();
        assert_eq!(
            listed.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(),
            vec!["ch1", "ch2"],
            "按 sort_index 升序"
        );
        // 异 id 同 (course_id, sort_index)：uk_chapter_sort（WHERE deleted=0）拒收。
        let dup = chapter("ch9", "c1", 10);
        assert!(upsert_chapters(&pool, &[dup]).await.is_err());
        // ch1 tombstone 后同行位可被复用（部分唯一索引口径）。
        assert_eq!(tombstone_chapter(&pool, "ch1").await.unwrap(), 1);
        let revived = chapter("ch9", "c1", 10);
        assert_eq!(upsert_chapters(&pool, &[revived]).await.unwrap(), 1);
        let tree = list_chapters_by_course(&pool, "c1").await.unwrap();
        assert_eq!(tree.len(), 3, "课程树含 tombstone 行");
        assert!(tree.iter().any(|c| c.id == "ch1" && c.deleted));
    }

    /// lesson upsert：章节内/课程内双列表 + uk_lesson_chapter 拒收 + 排 deleted。
    #[tokio::test]
    async fn lesson_upsert_and_lists() {
        let pool = pool().await;
        let rows = vec![
            lesson("l2", "ch1", "c1", 20),
            lesson("l1", "ch1", "c1", 10),
            lesson("l3", "ch2", "c1", 10),
            lesson("l9", "ch2", "c1", 30),
        ];
        assert_eq!(upsert_lessons(&pool, &rows).await.unwrap(), 4);
        assert_eq!(upsert_lessons(&pool, &rows).await.unwrap(), 4);
        let in_ch1 = list_lessons_by_chapter(&pool, "ch1").await.unwrap();
        assert_eq!(
            in_ch1.iter().map(|l| l.id.as_str()).collect::<Vec<_>>(),
            vec!["l1", "l2"]
        );
        // 异 id 同 (chapter_id, sort_index)：uk_lesson_chapter 拒收。
        assert!(upsert_lessons(&pool, &[lesson("l8", "ch1", "c1", 10)])
            .await
            .is_err());
        // l9 tombstone：课程列表（进度分母口径）排除，章节列表仍可见（含 tombstone）。
        assert_eq!(tombstone_lesson(&pool, "l9").await.unwrap(), 1);
        let by_course = list_lessons_by_course(&pool, "c1").await.unwrap();
        // 对齐 idx_lesson_course(course_id, sort_index)：sort 10 的 l1/l3 并列在前、sort 20 的 l2 居后；
        // 章节树序由 list_lessons_by_chapter 提供（本列表服务进度分母/前置校验）。
        assert_eq!(
            by_course.iter().map(|l| l.id.as_str()).collect::<Vec<_>>(),
            vec!["l1", "l3", "l2"]
        );
        assert!(get_lesson(&pool, "l9").await.unwrap().unwrap().deleted);
        assert_eq!(upsert_lessons(&pool, &[]).await.unwrap(), 0);
    }

    /// lesson_resource upsert：课时清单排序 + idx_res_ref 反向解析 + tombstone 收敛。
    #[tokio::test]
    async fn lesson_resource_upsert_and_ref_lookup() {
        let pool = pool().await;
        let rows = vec![
            resource("r2", "l1", 20),
            resource("r1", "l1", 10),
            resource("r3", "l2", 10),
        ];
        assert_eq!(upsert_lesson_resources(&pool, &rows).await.unwrap(), 3);
        assert_eq!(upsert_lesson_resources(&pool, &rows).await.unwrap(), 3);
        let in_l1 = list_resources_by_lesson(&pool, "l1").await.unwrap();
        assert_eq!(
            in_l1.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(),
            vec!["r1", "r2"]
        );
        // 反向解析（课时跳转 NavStack）：按 (domain, ref) 命中 r1/r3 各自的 ref。
        let back = list_resources_by_ref(&pool, "vision", "vision:r2")
            .await
            .unwrap();
        assert_eq!(back.len(), 1);
        assert_eq!(back[0].lesson_id, "l1");
        assert!(list_resources_by_ref(&pool, "media", "vision:r2")
            .await
            .unwrap()
            .is_empty());
        // uk_res_lesson：异 id 同 (lesson_id, sort_index) 拒收。
        assert!(upsert_lesson_resources(&pool, &[resource("r9", "l1", 10)])
            .await
            .is_err());
        // tombstone：课时清单排除，但反向解析仍可见（含 tombstone 行）。
        assert_eq!(tombstone_lesson_resource(&pool, "r1").await.unwrap(), 1);
        assert_eq!(
            list_resources_by_lesson(&pool, "l1").await.unwrap().len(),
            1
        );
        assert_eq!(
            list_resources_by_ref(&pool, "vision", "vision:r1")
                .await
                .unwrap()
                .len(),
            1
        );
        assert_eq!(tombstone_lesson_resource(&pool, "r1").await.unwrap(), 0);
        // r1 让位后同行位可复用。
        assert_eq!(
            upsert_lesson_resources(&pool, &[resource("r9", "l1", 10)])
                .await
                .unwrap(),
            1
        );
    }
}

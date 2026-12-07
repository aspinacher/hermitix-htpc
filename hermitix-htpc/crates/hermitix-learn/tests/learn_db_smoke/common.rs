#![cfg(test)]
#[allow(unused_imports)]
use hermitix_learn::db::{
    assignment::{list_submissions_by_user, upsert_submissions, SubmissionRow},
    assignment::{tombstone_assignment, upsert_assignments, AssignmentRow},
    connect,
    course::{get_course, list_courses_by_user, tombstone_course, upsert_courses, CourseRow},
    course::{
        list_resources_by_lesson, tombstone_lesson_resource, upsert_lesson_resources,
        LessonResourceRow,
    },
    course::{tombstone_lesson, upsert_lessons, LessonRow},
    course::{upsert_chapters, ChapterRow},
    deck::{list_due, tombstone_card, upsert_cards, upsert_decks, CardRow, DeckRow},
    enrollment::{
        clear_dirty, list_dirty_progress, upsert_enrollments, upsert_lesson_progress,
        EnrollmentRow, LessonProgressRow,
    },
    exam::{
        get_answer, list_questions_by_exam, upsert_answers, upsert_attempts, upsert_exams,
        upsert_questions, AnswerRow, AttemptRow, ExamRow, QuestionRow,
    },
    get_schema_mirror,
    outbox::{
        append as append_outbox, dead_letter, enqueue as enqueue_review, get as get_review_outbox,
        list_pending as list_review_pending, list_pending_entries,
        mark_attempt as mark_review_attempt, mark_entries_pushed,
        mark_pushed as mark_review_pushed, ReviewEnqueue,
    },
    quick_check,
    review::{
        append as append_review_log, list_by_batch as list_review_by_batch,
        list_by_user as list_review_by_user, ReviewLogRow,
    },
    run_migrations, set_schema_mirror,
};

pub async fn pool() -> sqlx::SqlitePool {
    let pool = connect("sqlite::memory:").await.unwrap();
    run_migrations(&pool).await.unwrap();
    pool
}

pub fn course(id: &str) -> CourseRow {
    CourseRow {
        id: id.into(),
        user_id: "u1".into(),
        title: "线性代数".into(),
        subtitle: None,
        description: Some("镜像（服务端 MySQL+S3=真相）".into()),
        cover_key: Some("learn/cover-1.jpg".into()),
        subject: Some("数学".into()),
        grade_level: None,
        status: "published".into(),
        visibility: "private".into(),
        estimated_minutes: Some(600),
        published_at: Some("2026-10-01T00:00:00.000Z".into()),
        server_rev: 0,
        server_updated_at: None,
        deleted: false,
        deleted_at: None,
    }
}

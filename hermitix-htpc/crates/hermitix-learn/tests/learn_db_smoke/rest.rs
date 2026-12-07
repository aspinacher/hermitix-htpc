#![cfg(test)]
use super::common::*;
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

/// 表清单逐名在册 + 反向断言：learn 无 items 视图、无 learn_ 前缀发明、无第二份 sync_state。
#[tokio::test]
async fn learn_db_table_roster_with_reverse_assertions() {
    let pool = pool().await;
    let names = [
        "course",
        "chapter",
        "lesson",
        "lesson_resource",
        "enrollment",
        "lesson_progress",
        "course_member",
        "assignment",
        "submission",
        "exam",
        "question",
        "attempt",
        "answer",
        "deck",
        "card",
        "review_log",
        "review_outbox",
        "deck_member",
        "card_deck_link",
        "sync_outbox",
        "schema_version",
    ];
    for name in names {
        let n: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?",
        )
        .bind(name)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(n, 1, "表 {name} 应在册");
    }
    // 反向 1：learn 域不建 items 视图（域稿 §L3.2 无 items 投影实体）。
    let items_view: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM sqlite_master WHERE name = 'items'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(items_view, 0);
    // 反向 2：表名口径=§L3.2 原名，不发明 learn_ 前缀。
    let prefixed: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name LIKE 'learn/_%' ESCAPE '/'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(prefixed, 0);
    // 反向 3：不建第二份 sync_state（LRN-E19 落 meta.db scope='learn'）。
    let sync_state: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'sync_state'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(sync_state, 0);
    // 反向 4：outbox 各一份（红线 §1.5）。
    let outboxes: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name IN \
         ('sync_outbox','review_outbox')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(outboxes, 2);
}

/// schema_version 可读镜像固定 'learn' + set 覆写 + quick_check。
#[tokio::test]
async fn learn_db_schema_mirror_and_quick_check() {
    let pool = pool().await;
    let (db, version) = get_schema_mirror(&pool).await.unwrap().unwrap();
    assert_eq!(db, "learn");
    assert_eq!(version, 1);
    set_schema_mirror(&pool, 9, "smoke override").await.unwrap();
    assert_eq!(get_schema_mirror(&pool).await.unwrap().unwrap().1, 9);
    set_schema_mirror(&pool, 1, "learn 0001_init")
        .await
        .unwrap();
    let uv: i64 = sqlx::query_scalar("PRAGMA user_version")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(
        uv, 1,
        "PRAGMA user_version 为权威，set_schema_mirror 不动它"
    );
    assert_eq!(quick_check(&pool).await.unwrap(), "ok");
}

/// 负例矩阵（对齐 03 §4.6 SQLite 实测 8 种拦截 + payload 边界 + tombstone 收敛）：
/// 全部由 DB CHECK/唯一索引拒收，且 quick_check 保持 ok（拒绝不损伤库）。
#[tokio::test]
async fn learn_db_greenfield_negative() {
    let pool = pool().await;

    // 负例 1：grade=4 越界（review_log CHECK 0..3）。
    assert!(append_review_log(
        &pool,
        &ReviewLogRow {
            id: "r9".into(),
            card_id: "k1".into(),
            user_id: "u1".into(),
            grade: 4,
            elapsed_ms: None,
            prev_ease: None,
            prev_interval_days: None,
            next_ease: None,
            next_interval_days: None,
            due_at: None,
            reviewed_at: "2026-11-01T10:00:00.000Z".into(),
            source: "client".into(),
            batch_id: None,
        },
    )
    .await
    .is_err());

    // 负例 2：lesson.kind 非闭集。
    assert!(upsert_lessons(
        &pool,
        &[LessonRow {
            id: "l9".into(),
            chapter_id: "ch1".into(),
            course_id: "c1".into(),
            title: "坏课时".into(),
            kind: "hologram".into(),
            sort_index: 10,
            duration_minutes: None,
            required: true,
            server_rev: 0,
            deleted: false,
            deleted_at: None,
        }]
    )
    .await
    .is_err());

    // 负例 3：question.kind 非闭集。
    assert!(upsert_questions(
        &pool,
        &[QuestionRow {
            id: "q9".into(),
            exam_id: "x1".into(),
            kind: "matrix".into(),
            stem: "坏题".into(),
            options_json: None,
            answer_json: None,
            score: 1,
            sort_index: 10,
            explanation: None,
            server_rev: 0,
            deleted: false,
            deleted_at: None,
        }]
    )
    .await
    .is_err());

    // 负例 4：attempts_allowed=0（exam CHECK >= 1）。
    assert!(upsert_exams(
        &pool,
        &[ExamRow {
            id: "xz".into(),
            course_id: "c1".into(),
            title: "坏考试".into(),
            description: None,
            duration_minutes: None,
            question_count: None,
            max_score: None,
            pass_score: None,
            attempts_allowed: 0,
            open_at: None,
            close_at: None,
            shuffle_questions: false,
            server_rev: 0,
            deleted: false,
            deleted_at: None,
        }]
    )
    .await
    .is_err());

    // 负例 5：唯一键冲突矩阵（enrollment/attempt/chapter 同自然键异 id 拒收）。
    upsert_enrollments(
        &pool,
        &[EnrollmentRow {
            id: "e1".into(),
            course_id: "c1".into(),
            user_id: "u1".into(),
            status: "active".into(),
            progress_percent: 0,
            last_lesson_id: None,
            enrolled_at: None,
            completed_at: None,
            server_rev: 0,
        }],
    )
    .await
    .unwrap();
    assert!(upsert_enrollments(
        &pool,
        &[EnrollmentRow {
            id: "e9".into(),
            course_id: "c1".into(),
            user_id: "u1".into(),
            status: "active".into(),
            progress_percent: 0,
            last_lesson_id: None,
            enrolled_at: None,
            completed_at: None,
            server_rev: 0,
        }]
    )
    .await
    .is_err());

    upsert_chapters(
        &pool,
        &[ChapterRow {
            id: "ch1".into(),
            course_id: "c1".into(),
            title: "第一章".into(),
            description: None,
            sort_index: 10,
            server_rev: 0,
            deleted: false,
            deleted_at: None,
        }],
    )
    .await
    .unwrap();
    assert!(upsert_chapters(
        &pool,
        &[ChapterRow {
            id: "ch9".into(),
            course_id: "c1".into(),
            title: "同位".into(),
            description: None,
            sort_index: 10,
            server_rev: 0,
            deleted: false,
            deleted_at: None,
        }]
    )
    .await
    .is_err());

    upsert_attempts(
        &pool,
        &[AttemptRow {
            id: "t1".into(),
            exam_id: "x1".into(),
            user_id: "u1".into(),
            attempt_no: 1,
            status: "graded".into(),
            started_at: None,
            submitted_at: None,
            duration_used_sec: None,
            score: None,
            server_rev: 0,
        }],
    )
    .await
    .unwrap();
    assert!(upsert_attempts(
        &pool,
        &[AttemptRow {
            id: "t9".into(),
            exam_id: "x1".into(),
            user_id: "u1".into(),
            attempt_no: 1,
            status: "graded".into(),
            started_at: None,
            submitted_at: None,
            duration_used_sec: None,
            score: None,
            server_rev: 0,
        }]
    )
    .await
    .is_err());

    // 负例 6：answer 同 (attempt,question) 重复。
    let base_ans = AnswerRow {
        id: "n1".into(),
        attempt_id: "t1".into(),
        question_id: "q1".into(),
        response_json: Some("{}".into()),
        awarded_score: None,
        graded_by: None,
        graded_at: None,
    };
    upsert_answers(&pool, std::slice::from_ref(&base_ans))
        .await
        .unwrap();
    let mut dup = base_ans;
    dup.id = "n9".into();
    assert!(upsert_answers(&pool, &[dup]).await.is_err());

    // 负例 7：payload 非法 JSON 边界拒绝（card tags_json / question answer_json）。
    assert!(upsert_cards(
        &pool,
        &[CardRow {
            id: "k9".into(),
            deck_id: "d1".into(),
            user_id: "u1".into(),
            front: "f".into(),
            back: "b".into(),
            tags_json: Some("{not-json".into()),
            lesson_id: None,
            ease: 250,
            interval_days: 0,
            due_at: "2026-11-01T00:00:00.000Z".into(),
            lapses: 0,
            last_grade: None,
            last_reviewed_at: None,
            share_code: None,
            server_rev: 0,
            deleted: false,
            deleted_at: None,
        }]
    )
    .await
    .is_err());

    // 负例 8：空批 upsert 直接 0，不查库。
    assert_eq!(upsert_courses(&pool, &[]).await.unwrap(), 0);
    assert_eq!(upsert_cards(&pool, &[]).await.unwrap(), 0);
    assert_eq!(upsert_questions(&pool, &[]).await.unwrap(), 0);

    // CHECK/唯一索引拒绝均不损伤库。
    assert_eq!(quick_check(&pool).await.unwrap(), "ok");
}

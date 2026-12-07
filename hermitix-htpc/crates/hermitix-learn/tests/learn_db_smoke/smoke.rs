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

#[tokio::test]
async fn learn_db_greenfield_smoke() {
    let pool = pool().await;

    // 幂等：迁移二次执行 no-op；user_version=1（全局台账 0010）；schema 镜像固定 'learn'。
    run_migrations(&pool).await.unwrap();
    let uv: i64 = sqlx::query_scalar("PRAGMA user_version")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(uv, 1);
    let (db, version) = get_schema_mirror(&pool).await.unwrap().unwrap();
    assert_eq!(db, "learn");
    assert_eq!(version, 1);

    // LMS 内容链：course→chapter→lesson→lesson_resource 全 roundtrip。
    assert_eq!(upsert_courses(&pool, &[course("c1")]).await.unwrap(), 1);
    assert_eq!(
        get_course(&pool, "c1").await.unwrap().unwrap().title,
        "线性代数"
    );
    upsert_chapters(
        &pool,
        &[ChapterRow {
            id: "ch1".into(),
            course_id: "c1".into(),
            title: "矩阵".into(),
            description: None,
            sort_index: 10,
            server_rev: 0,
            deleted: false,
            deleted_at: None,
        }],
    )
    .await
    .unwrap();
    upsert_lessons(
        &pool,
        &[LessonRow {
            id: "l1".into(),
            chapter_id: "ch1".into(),
            course_id: "c1".into(),
            title: "矩阵乘法".into(),
            kind: "video".into(),
            sort_index: 10,
            duration_minutes: Some(25),
            required: true,
            server_rev: 0,
            deleted: false,
            deleted_at: None,
        }],
    )
    .await
    .unwrap();
    upsert_lesson_resources(
        &pool,
        &[LessonResourceRow {
            id: "r1".into(),
            lesson_id: "l1".into(),
            resource_domain: "vision".into(),
            resource_ref: "vision:matrix".into(),
            resource_role: "primary".into(),
            sort_index: 10,
            note: None,
            server_rev: 0,
            deleted: false,
            deleted_at: None,
        }],
    )
    .await
    .unwrap();
    assert_eq!(
        list_resources_by_lesson(&pool, "l1").await.unwrap().len(),
        1
    );

    // 报名进度链：enrollment→lesson_progress（dirty 待推→clear_dirty）。
    upsert_enrollments(
        &pool,
        &[EnrollmentRow {
            id: "e1".into(),
            course_id: "c1".into(),
            user_id: "u1".into(),
            status: "active".into(),
            progress_percent: 0,
            last_lesson_id: Some("l1".into()),
            enrolled_at: Some("2026-10-02T00:00:00.000Z".into()),
            completed_at: None,
            server_rev: 0,
        }],
    )
    .await
    .unwrap();
    upsert_lesson_progress(
        &pool,
        &[LessonProgressRow {
            id: "p1".into(),
            enrollment_id: "e1".into(),
            lesson_id: "l1".into(),
            status: "completed".into(),
            progress_percent: 100,
            position_str: None,
            started_at: Some("2026-10-03T00:00:00.000Z".into()),
            completed_at: Some("2026-10-03T01:00:00.000Z".into()),
            server_rev: 0,
            dirty: true,
        }],
    )
    .await
    .unwrap();
    assert_eq!(list_dirty_progress(&pool, 10).await.unwrap().len(), 1);
    assert_eq!(clear_dirty(&pool, "p1").await.unwrap(), 1);
    assert!(list_dirty_progress(&pool, 10).await.unwrap().is_empty());

    // 作业链：assignment→submission。
    upsert_assignments(
        &pool,
        &[AssignmentRow {
            id: "a1".into(),
            course_id: "c1".into(),
            lesson_id: Some("l1".into()),
            title: "矩阵练习".into(),
            description: None,
            submission_type: "text".into(),
            due_at: Some("2026-10-20T00:00:00.000Z".into()),
            max_score: Some(100),
            allow_late: false,
            server_rev: 0,
            deleted: false,
            deleted_at: None,
        }],
    )
    .await
    .unwrap();
    upsert_submissions(
        &pool,
        &[SubmissionRow {
            id: "s1".into(),
            assignment_id: "a1".into(),
            enrollment_id: "e1".into(),
            user_id: "u1".into(),
            version: 1,
            content_text: Some("本地作答".into()),
            file_key: None,
            url: None,
            status: "submitted".into(),
            submitted_at: Some("2026-10-19T00:00:00.000Z".into()),
            score: None,
            feedback: None,
            graded_by: None,
            graded_at: None,
            server_rev: 0,
        }],
    )
    .await
    .unwrap();
    assert_eq!(
        list_submissions_by_user(&pool, "u1").await.unwrap().len(),
        1
    );

    // 考试链：exam→question→attempt→answer 全 roundtrip（answer_json 缓存可读）。
    upsert_exams(
        &pool,
        &[ExamRow {
            id: "x1".into(),
            course_id: "c1".into(),
            title: "期中测验".into(),
            description: None,
            duration_minutes: Some(45),
            question_count: Some(2),
            max_score: Some(100),
            pass_score: Some(60),
            attempts_allowed: 1,
            open_at: Some("2026-11-01T00:00:00.000Z".into()),
            close_at: Some("2026-11-30T00:00:00.000Z".into()),
            shuffle_questions: false,
            server_rev: 0,
            deleted: false,
            deleted_at: None,
        }],
    )
    .await
    .unwrap();
    upsert_questions(
        &pool,
        &[
            QuestionRow {
                id: "q1".into(),
                exam_id: "x1".into(),
                kind: "single_choice".into(),
                stem: "1+1=?".into(),
                options_json: Some("[{\"key\":\"A\",\"text\":\"2\"}]".into()),
                answer_json: Some("{\"key\":\"A\"}".into()),
                score: 50,
                sort_index: 10,
                explanation: None,
                server_rev: 0,
                deleted: false,
                deleted_at: None,
            },
            QuestionRow {
                id: "q2".into(),
                exam_id: "x1".into(),
                kind: "true_false".into(),
                stem: "矩阵乘法满足交换律".into(),
                options_json: None,
                answer_json: Some("{\"key\":\"B\"}".into()),
                score: 50,
                sort_index: 20,
                explanation: None,
                server_rev: 0,
                deleted: false,
                deleted_at: None,
            },
        ],
    )
    .await
    .unwrap();
    assert_eq!(list_questions_by_exam(&pool, "x1").await.unwrap().len(), 2);
    upsert_attempts(
        &pool,
        &[AttemptRow {
            id: "t1".into(),
            exam_id: "x1".into(),
            user_id: "u1".into(),
            attempt_no: 1,
            status: "graded".into(),
            started_at: Some("2026-11-02T00:00:00.000Z".into()),
            submitted_at: Some("2026-11-02T00:40:00.000Z".into()),
            duration_used_sec: Some(2400),
            score: Some(100),
            server_rev: 0,
        }],
    )
    .await
    .unwrap();
    upsert_answers(
        &pool,
        &[AnswerRow {
            id: "n1".into(),
            attempt_id: "t1".into(),
            question_id: "q1".into(),
            response_json: Some("{\"key\":\"A\"}".into()),
            awarded_score: Some(50),
            graded_by: Some("teacher".into()),
            graded_at: Some("2026-11-02T01:00:00.000Z".into()),
        }],
    )
    .await
    .unwrap();
    let ans = get_answer(&pool, "n1").await.unwrap().unwrap();
    assert_eq!(ans.awarded_score, Some(50));

    // 记忆卡族：deck→card→review_log→review_outbox（本地 SM-2 写列 + 评级即时入队）。
    upsert_decks(
        &pool,
        &[DeckRow {
            id: "d1".into(),
            user_id: "u1".into(),
            name: "数学公式".into(),
            description: None,
            visibility: "private".into(),
            server_rev: 0,
            deleted: false,
            deleted_at: None,
        }],
    )
    .await
    .unwrap();
    upsert_cards(
        &pool,
        &[CardRow {
            id: "k1".into(),
            deck_id: "d1".into(),
            user_id: "u1".into(),
            front: "det(AB)".into(),
            back: "det(A)det(B)".into(),
            tags_json: Some("[\"线代\"]".into()),
            lesson_id: Some("l1".into()),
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
        }],
    )
    .await
    .unwrap();
    // 复习队列本地排序（到期卡在前；服务端 limit50 硬编码兜底 D-LEARN-01）。
    let due = list_due(&pool, "u1", 10).await.unwrap();
    assert_eq!(due.len(), 1);
    assert_eq!(due[0].id, "k1");
    // review_log 只追加（含 LEARN-G19 快照列）。
    append_review_log(
        &pool,
        &ReviewLogRow {
            id: "r1".into(),
            card_id: "k1".into(),
            user_id: "u1".into(),
            grade: 3,
            elapsed_ms: Some(3000),
            prev_ease: Some(250),
            prev_interval_days: Some(0),
            next_ease: Some(260),
            next_interval_days: Some(1),
            due_at: Some("2026-11-02T00:00:00.000Z".into()),
            reviewed_at: "2026-11-01T10:00:00.000Z".into(),
            source: "client".into(),
            batch_id: Some("b-1".into()),
        },
    )
    .await
    .unwrap();
    assert_eq!(list_review_by_user(&pool, "u1", 10).await.unwrap().len(), 1);
    assert_eq!(list_review_by_batch(&pool, "b-1").await.unwrap().len(), 1);
    // review_outbox 状态机：enqueue→pending→mark_pushed。
    let rid = enqueue_review(
        &pool,
        &ReviewEnqueue {
            card_id: "k1".into(),
            grade: 3,
            client_computed_ease: 260,
            client_computed_interval_days: 1,
            client_computed_due_at: "2026-11-02T00:00:00.000Z".into(),
            graded_at: "2026-11-01T10:00:00.000Z".into(),
            batch_id: "b-1".into(),
        },
    )
    .await
    .unwrap();
    assert_eq!(list_review_pending(&pool, 10).await.unwrap().len(), 1);
    assert_eq!(mark_review_pushed(&pool, rid).await.unwrap(), 1);
    assert!(list_review_pending(&pool, 10).await.unwrap().is_empty());
    assert_eq!(
        get_review_outbox(&pool, rid).await.unwrap().unwrap().pushed,
        1
    );

    // sync_outbox（§5.1 范本）：lesson_progress 写意图 enqueue→mark_pushed 批量。
    let sid = append_outbox(
        &pool,
        "lesson_progress",
        "p1",
        "upsert",
        Some("{\"status\":\"completed\"}"),
        1,
        None,
    )
    .await
    .unwrap();
    assert_eq!(list_pending_entries(&pool, 10).await.unwrap().len(), 1);
    assert_eq!(mark_entries_pushed(&pool, &[sid]).await.unwrap(), 1);
    assert!(list_pending_entries(&pool, 10).await.unwrap().is_empty());

    // tombstone 收敛：course/lesson/resource/assignment/card 删后列表排除、get 仍可见（UI 层兜底）。
    assert_eq!(tombstone_course(&pool, "c1").await.unwrap(), 1);
    assert!(list_courses_by_user(&pool, "u1").await.unwrap().is_empty());
    assert!(get_course(&pool, "c1").await.unwrap().unwrap().deleted);
    assert_eq!(tombstone_lesson(&pool, "l1").await.unwrap(), 1);
    assert_eq!(tombstone_lesson_resource(&pool, "r1").await.unwrap(), 1);
    assert!(list_resources_by_lesson(&pool, "l1")
        .await
        .unwrap()
        .is_empty());
    assert_eq!(tombstone_assignment(&pool, "a1").await.unwrap(), 1);
    assert_eq!(tombstone_card(&pool, "k1").await.unwrap(), 1);
    assert!(list_due(&pool, "u1", 10).await.unwrap().is_empty());

    // 死信路径佐证：8 次尝试后 pushed=-1（§5.2 重试预算）。
    let did = enqueue_review(
        &pool,
        &ReviewEnqueue {
            card_id: "k9".into(),
            grade: 1,
            client_computed_ease: 250,
            client_computed_interval_days: 1,
            client_computed_due_at: "2026-11-02T00:00:00.000Z".into(),
            graded_at: "2026-11-01T11:00:00.000Z".into(),
            batch_id: "b-2".into(),
        },
    )
    .await
    .unwrap();
    for _ in 0..8 {
        mark_review_attempt(&pool, did, "net down").await.unwrap();
    }
    assert_eq!(dead_letter(&pool, did).await.unwrap(), 1);
    assert!(list_review_pending(&pool, 10).await.unwrap().is_empty());

    // 21 表在册 + 收尾快检。
    let tables: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name IN (\
         'course','chapter','lesson','lesson_resource','enrollment','lesson_progress', \
         'course_member','assignment','submission','exam','question','attempt','answer', \
         'deck','card','review_log','review_outbox','deck_member','card_deck_link', \
         'sync_outbox','schema_version')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(tables, 21);
    assert_eq!(quick_check(&pool).await.unwrap(), "ok");
}

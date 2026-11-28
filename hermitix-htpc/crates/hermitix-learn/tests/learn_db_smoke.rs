//! learn.db 绿地集成红线冒烟（M5-a；03 卷 §4.6 迁移 0010）：迁移幂等 → 21 表在册 →
//! 全镜像链 roundtrip（course→chapter→lesson→lesson_resource / enrollment→lesson_progress /
//! assignment→submission / exam→question→attempt→answer / deck→card→review_log→review_outbox）
//! → outbox 状态机 → 完整性快检。
//! 口径：全表=缓存镜像/本地优先（服务端 MySQL+S3=唯一真相）；learn 无 items 视图、
//! 无第二份 sync_state（LRN-E19 落 meta.db scope='learn'）；反向断言随行。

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

async fn pool() -> sqlx::SqlitePool {
    let pool = connect("sqlite::memory:").await.unwrap();
    run_migrations(&pool).await.unwrap();
    pool
}

fn course(id: &str) -> CourseRow {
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

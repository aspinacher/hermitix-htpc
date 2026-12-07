#![cfg(test)]
#[allow(unused_imports)]
use super::session::*;
#[allow(unused_imports)]
use super::types::*;
#[allow(unused_imports)]
use super::*;
#[allow(unused_imports)]
use crate::cards::CardDto;
#[allow(unused_imports)]
use crate::client::{LearnClient, LearnError};
#[allow(unused_imports)]
use crate::db::deck::{self, CardBrief, CardRow};
#[allow(unused_imports)]
use crate::db::outbox;
#[allow(unused_imports)]
use crate::db::review::{self as review_log_db, ReviewLogRow};
#[allow(unused_imports)]
use crate::decks::db_err;
#[allow(unused_imports)]
use crate::sm2;
#[allow(unused_imports)]
use chrono::{DateTime, Utc};
#[allow(unused_imports)]
use hermitix_net::Queue;
#[allow(unused_imports)]
use serde::{Deserialize, Serialize};
#[allow(unused_imports)]
use sqlx::SqlitePool;
#[allow(unused_imports)]
use std::collections::HashSet;
#[allow(unused_imports)]
use std::time::Duration;

#[allow(unused_imports)]
use super::*;
#[allow(unused_imports)]
use crate::db::{connect, run_migrations};
#[allow(unused_imports)]
use chrono::{Duration as CDuration, TimeZone};
#[allow(unused_imports)]
use hermitix_net::UserInfo;

async fn pool() -> SqlitePool {
    let p = connect("sqlite::memory:").await.expect("pool");
    run_migrations(&p).await.expect("migrations");
    p
}

async fn logged_client(server: &mockito::Server) -> LearnClient {
    let client = LearnClient::connect(server.url().as_str())
        .await
        .expect("client");
    client
        .tokens()
        .apply(
            String::from("at-test"),
            Some(String::from("rt-test")),
            3600,
            Some(UserInfo {
                user_id: String::from("u1"),
                username: String::from("tester"),
                ..Default::default()
            }),
        )
        .await;
    client
}

fn envelope(data: serde_json::Value) -> String {
    serde_json::json!({"code":"ok","message":"","traceId":"t-review","data":data}).to_string()
}

/// 固定 now（单测确定性；ISO 与 DB TXT_NOW 同格式）。
fn fixed_now() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 11, 29, 10, 0, 0).unwrap()
}

fn card(id: &str, deck_id: &str, due_at: &str) -> CardRow {
    CardRow {
        id: id.into(),
        deck_id: deck_id.into(),
        user_id: String::from("u1"),
        front: format!("面-{id}"),
        back: format!("背-{id}"),
        tags_json: None,
        lesson_id: None,
        ease: 250,
        interval_days: 0,
        due_at: due_at.into(),
        lapses: 0,
        last_grade: None,
        last_reviewed_at: None,
        share_code: None,
        server_rev: 0,
        deleted: false,
        deleted_at: None,
    }
}

/// 到期卡（due_at<=now）+ 未到期卡不入队。
async fn seed_due(pool: &SqlitePool, cards: &[CardRow]) {
    // 直接 SQL 落库（绕过业务层写入路径，仅造镜像态）。
    for c in cards {
        let sql = "INSERT INTO card(id, deck_id, user_id, front, back, tags_json, lesson_id, \
                   ease, interval_days, due_at, lapses, last_grade, last_reviewed_at, \
                   share_code, server_rev, deleted, deleted_at) \
                   VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)";
        sqlx::query(sql)
            .bind(&c.id)
            .bind(&c.deck_id)
            .bind(&c.user_id)
            .bind(&c.front)
            .bind(&c.back)
            .bind(c.tags_json.as_deref())
            .bind(c.lesson_id.as_deref())
            .bind(c.ease)
            .bind(c.interval_days)
            .bind(&c.due_at)
            .bind(c.lapses)
            .bind(c.last_grade)
            .bind(c.last_reviewed_at.as_deref())
            .bind(c.share_code.as_deref())
            .bind(c.server_rev)
            .bind(c.deleted)
            .bind(c.deleted_at.as_deref())
            .execute(pool)
            .await
            .expect("seed card");
    }
}

/// 到期队列按 due_at 升序 + 未到期/已删不出 + 单会话上限截断到 100。
#[tokio::test]
async fn due_queue_orders_by_due_at_and_caps_session() {
    let p = pool().await;
    let mut cards = vec![
        card("k-early", "d1", "2020-01-01T00:00:00.000Z"),
        card("k-mid", "d1", "2020-06-01T00:00:00.000Z"),
        card("k-now", "d1", "2020-12-01T00:00:00.000Z"),
        card("k-late", "d1", "2020-12-31T23:00:00.000Z"),
        // 远未到期不入队。
        card("k-future", "d1", "2099-01-01T00:00:00.000Z"),
        // tombstone 不入队。
        card("k-dead", "d1", "2020-03-01T00:00:00.000Z"),
    ];
    cards
        .iter_mut()
        .find(|c| c.id == "k-dead")
        .expect("k-dead 在种子内")
        .deleted = true;
    seed_due(&p, &cards).await;
    // 另外两张卡组的到期卡（全量口径应收）。
    seed_due(&p, &[card("k-other", "d2", "2020-02-01T00:00:00.000Z")]).await;

    let session = SessionQueue::open(&p, "u1", None).await.expect("open");
    assert_eq!(session.deck_id(), None);
    let ids: Vec<&str> = session.remaining_ids();
    assert_eq!(
        ids,
        vec!["k-early", "k-other", "k-mid", "k-now", "k-late"],
        "due_at 升序；未到期与 tombstone 排除"
    );

    // 卡组维度本地过滤（D-LEARN-02）。
    let scoped = SessionQueue::open(&p, "u1", Some("d2"))
        .await
        .expect("scoped");
    assert_eq!(scoped.remaining_ids(), vec!["k-other"]);
}

/// 堆积保护：105 张到期卡 → 单会话只出示 100（cap_session 纯函数同口径）。
#[tokio::test]
async fn session_cap_stops_at_100() {
    let p = pool().await;
    let cards: Vec<CardRow> = (0..105)
        .map(|i| {
            card(
                &format!("k{i:03}"),
                "d1",
                &format!("2026-11-{:02}T00:00:00.000Z", i % 28 + 1),
            )
        })
        .collect();
    seed_due(&p, &cards).await;
    let session = SessionQueue::open(&p, "u1", None).await.expect("open");
    assert_eq!(session.remaining(), SESSION_CAP);
    // 纯函数直接喂超长序列（同口径同截断）。
    let briefs = deck::list_due(&p, "u1", LOCAL_DUE_SCAN).await.unwrap();
    assert_eq!(cap_session(briefs.clone()).len(), SESSION_CAP);
    assert_eq!(briefs.len(), 105, "本地全量排序未截断（截断在会话层）");
}

/// 翻→评→下一张三操作 + 评级后 card 调度态即时生效（离线缓存排期）。
#[tokio::test]
async fn flip_grade_next_three_steps() {
    let p = pool().await;
    seed_due(
        &p,
        &[
            card("k1", "d1", "2026-11-20T00:00:00.000Z"),
            card("k2", "d1", "2026-11-21T00:00:00.000Z"),
        ],
    )
    .await;
    let mut session = SessionQueue::open(&p, "u1", None).await.expect("open");
    assert_eq!(session.current().map(|c| c.id.as_str()), Some("k1"));

    // ① 翻：取当前卡全文（含背面）。
    let flipped = session.flip(&p).await.expect("flip").expect("有卡");
    assert_eq!(flipped.id, "k1");
    assert_eq!(flipped.back, "背-k1");

    // ② 评：SM-2 本地计算 + 双写 + 调度态即时生效。
    let outcome = session
        .grade(&p, 2, Some(4200), fixed_now())
        .await
        .expect("grade");
    assert_eq!(outcome.card_id, "k1");
    // grade 2：interval=round(0? 1 : 0×250/100) → cur=0 → interval=1；ease 不动 250。
    assert_eq!((outcome.ease, outcome.interval_days), (250, 1));
    assert_eq!(outcome.due_at, fixed_now() + CDuration::days(1));
    assert_eq!(outcome.remaining, 2, "未 advance 前剩余 2");
    assert_eq!(session.graded_count(), 1);
    assert_eq!(session.batch_id(), outcome.batch_id);

    let row = deck::get_card(&p, "k1").await.unwrap().expect("row");
    assert_eq!((row.ease, row.interval_days), (250, 1));
    assert_eq!(row.due_at, "2026-11-30T10:00:00.000Z");
    assert_eq!(row.last_grade, Some(2));
    assert_eq!(
        row.last_reviewed_at.as_deref(),
        Some("2026-11-29T10:00:00.000Z")
    );
    assert_eq!(row.lapses, 0);

    // 未 advance 前重复评同一张 → Validation（不重复出示、不双写）。
    let dup = session.grade(&p, 2, None, fixed_now()).await;
    assert!(
        matches!(dup, Err(LearnError::Validation(ref m)) if m.contains("已评级")),
        "{dup:?}"
    );
    assert_eq!(
        review_log_db::list_by_card(&p, "k1").await.unwrap().len(),
        1,
        "未双写"
    );

    // ③ 下一张：指针前移，出示第二张。
    assert_eq!(session.advance().map(|c| c.id.as_str()), Some("k2"));
    let outcome2 = session
        .grade(&p, 0, None, fixed_now())
        .await
        .expect("grade k2");
    assert_eq!(outcome2.card_id, "k2");
    // grade 0：ease=max(130,250-20)=230、interval=1、lapses+1。
    assert_eq!((outcome2.ease, outcome2.interval_days), (230, 1));
    let row2 = deck::get_card(&p, "k2").await.unwrap().expect("row2");
    assert_eq!(row2.lapses, 1);
    assert!(session.advance().is_none(), "会话结束");
    assert_eq!(session.remaining(), 0);
    // 评审结束后的 grade → Validation（无待评卡）。
    let end = session.grade(&p, 3, None, fixed_now()).await;
    assert!(
        matches!(end, Err(LearnError::Validation(ref m)) if m.contains("会话已结束")),
        "{end:?}"
    );
}

/// 双写同事务：review_log append-only + review_outbox enqueue + card 排期同生同灭。
#[tokio::test]
async fn double_write_log_and_outbox_same_transaction() {
    let p = pool().await;
    seed_due(&p, &[card("k1", "d1", "2026-11-20T00:00:00.000Z")]).await;
    let mut session = SessionQueue::open(&p, "u1", None).await.expect("open");
    let outcome = session
        .grade(&p, 3, Some(900), fixed_now())
        .await
        .expect("grade");
    // 同批：review_log 1 行（对账唯一真相）+ review_outbox 1 行待推。
    let logs = review_log_db::list_by_batch(&p, &outcome.batch_id)
        .await
        .unwrap();
    assert_eq!(logs.len(), 1);
    assert_eq!(logs[0].id, outcome.log_id);
    assert_eq!((logs[0].grade, logs[0].card_id.as_str()), (3, "k1"));
    assert_eq!(logs[0].prev_ease, Some(250));
    assert_eq!(logs[0].next_ease, Some(265), "g3 先行更新 ease");
    assert_eq!(logs[0].source, "client");
    let pending = outbox::list_pending(&p, 10).await.unwrap();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].batch_id, outcome.batch_id);
    assert_eq!(
        (
            pending[0].client_computed_ease,
            pending[0].client_computed_interval_days
        ),
        (265, 2),
        "outbox 记客户端计算值（服务端终态校准输入）"
    );
    assert_eq!(pending[0].graded_at, "2026-11-29T10:00:00.000Z");
    assert_eq!(quick_check_ok(&p).await, "ok");
}

/// 事务原子性：第三步 card upsert 失败（tags_json 非合法 JSON）→ log 与 outbox
/// 一并回滚（半边状态不可见）。
#[tokio::test]
async fn double_write_rolls_back_atomically() {
    let p = pool().await;
    seed_due(&p, &[card("k1", "d1", "2026-11-20T00:00:00.000Z")]).await;
    // 直接 SQL 塞入非法 payload（绕过 upsert 的 JSON 边界校验），使第三步必败。
    sqlx::query("UPDATE card SET tags_json = ? WHERE id = 'k1'")
        .bind("not-json")
        .execute(&p)
        .await
        .unwrap();
    let mut session = SessionQueue::open(&p, "u1", None).await.expect("open");
    let err = session
        .grade(&p, 2, None, fixed_now())
        .await
        .expect_err("第三步应败");
    assert!(
        matches!(err, LearnError::Internal(ref m) if m.contains("learn db")),
        "{err:?}"
    );
    assert!(
        review_log_db::list_by_card(&p, "k1")
            .await
            .unwrap()
            .is_empty(),
        "review_log 不落半边行"
    );
    assert!(
        outbox::list_pending(&p, 10).await.unwrap().is_empty(),
        "review_outbox 不落半边行"
    );
    assert_eq!(session.graded_count(), 0, "会话态不前进");
}

/// grade 越界本地前置拒绝（等服务端 400 前先拒；零写入零 HTTP）。
#[tokio::test]
async fn grade_validation_rejects_before_writes() {
    let p = pool().await;
    seed_due(&p, &[card("k1", "d1", "2026-11-20T00:00:00.000Z")]).await;
    let mut session = SessionQueue::open(&p, "u1", None).await.expect("open");
    for bad in [4i64, -1] {
        let err = session
            .grade(&p, bad, None, fixed_now())
            .await
            .expect_err("应拒");
        assert!(
            matches!(err, LearnError::Validation(ref m) if m.contains("grade 须为 0~3")),
            "{err:?}"
        );
    }
    assert_eq!(validate_grade(0), Ok(()));
    assert_eq!(validate_grade(3), Ok(()));
    assert!(review_log_db::list_by_card(&p, "k1")
        .await
        .unwrap()
        .is_empty());
    assert!(outbox::list_pending(&p, 10).await.unwrap().is_empty());
}

/// drain 成功：逐条 POST → mark_pushed（pushed=1 不再 pending）+ 终态一致 diverged=0。
#[tokio::test]
async fn drain_posts_pending_and_marks_pushed() {
    let mut server = mockito::Server::new_async().await;
    let m1 = server
        .mock("POST", "/api/learn/review/k1")
        .with_status(200)
        .with_header("content-type", "application/json")
        .match_body(mockito::Matcher::PartialJson(
            serde_json::json!({"grade": 2}),
        ))
        .with_body(envelope(serde_json::json!({
            "cardId":"k1","grade":2,"ease":250,"intervalDays":1,
            "dueAt":"2026-11-30T10:00:00"
        })))
        .expect(1)
        .create_async()
        .await;
    let m2 = server
        .mock("POST", "/api/learn/review/k2")
        .with_status(200)
        .with_header("content-type", "application/json")
        .match_body(mockito::Matcher::PartialJson(
            serde_json::json!({"grade": 3}),
        ))
        .with_body(envelope(serde_json::json!({
            "cardId":"k2","grade":3,"ease":265,"intervalDays":2,
            "dueAt":"2026-12-01T10:00:00"
        })))
        .expect(1)
        .create_async()
        .await;
    let client = logged_client(&server).await;
    let p = pool().await;
    for (card_id, grade, ease, interval) in [("k1", 2i64, 250i64, 1i64), ("k2", 3, 265, 2)] {
        outbox::enqueue(
            &p,
            &outbox::ReviewEnqueue {
                card_id: card_id.into(),
                grade,
                client_computed_ease: ease,
                client_computed_interval_days: interval,
                client_computed_due_at: String::from("2026-11-30T10:00:00.000Z"),
                graded_at: String::from("2026-11-29T10:00:00.000Z"),
                batch_id: String::from("b-drain"),
            },
        )
        .await
        .unwrap();
    }
    let report = drain(&client, &p, Duration::ZERO).await.expect("drain");
    assert_eq!(report.pushed, 2);
    assert_eq!(report.diverged, 0);
    assert_eq!(report.retried, 0);
    assert_eq!(report.dead_lettered, 0);
    assert!(
        outbox::list_pending(&p, 10).await.unwrap().is_empty(),
        "无待推"
    );
    assert_eq!(outbox::get(&p, 1).await.unwrap().unwrap().pushed, 1);
    assert_eq!(outbox::get(&p, 2).await.unwrap().unwrap().pushed, 1);
    m1.assert_async().await;
    m2.assert_async().await;
}

/// drain 失败：mark_attempt 退避（attempts+1）；服务端终态与本地计算不一致计入 diverged。
#[tokio::test]
async fn drain_failure_marks_attempt_and_backs_off() {
    let mut server = mockito::Server::new_async().await;
    let m = server
        .mock("POST", "/api/learn/review/k1")
        .with_status(500)
        .with_header("content-type", "application/json")
        .with_body(String::from(
            "{\"code\":\"INTERNAL_ERROR\",\"message\":\"mock upstream down\"}",
        ))
        .expect(1)
        .create_async()
        .await;
    let diverge = server
        .mock("POST", "/api/learn/review/k2")
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(envelope(serde_json::json!({
            "cardId":"k2","grade":2,"ease":999,"intervalDays":9,
            "dueAt":"2026-12-01T10:00:00"
        })))
        .expect(1)
        .create_async()
        .await;
    let client = logged_client(&server).await;
    let p = pool().await;
    outbox::enqueue(
        &p,
        &outbox::ReviewEnqueue {
            card_id: String::from("k1"),
            grade: 2,
            client_computed_ease: 250,
            client_computed_interval_days: 1,
            client_computed_due_at: String::from("2026-11-30T10:00:00.000Z"),
            graded_at: String::from("2026-11-29T10:00:00.000Z"),
            batch_id: String::from("b-fail"),
        },
    )
    .await
    .unwrap();
    outbox::enqueue(
        &p,
        &outbox::ReviewEnqueue {
            card_id: String::from("k2"),
            grade: 2,
            client_computed_ease: 250,
            client_computed_interval_days: 1,
            client_computed_due_at: String::from("2026-11-30T10:00:00.000Z"),
            graded_at: String::from("2026-11-29T10:00:00.000Z"),
            batch_id: String::from("b-fail"),
        },
    )
    .await
    .unwrap();
    // max_sleep=ZERO → 单测不等真实退避（退避时长由 backoff_delay 纯函数断言）。
    let report = drain(&client, &p, Duration::ZERO).await.expect("drain");
    assert_eq!(report.pushed, 1);
    assert_eq!(report.retried, 1);
    assert_eq!(
        report.diverged, 1,
        "服务端 recompute 与本地计算不一致计入对账"
    );
    let stuck = outbox::get(&p, 1).await.unwrap().unwrap();
    assert_eq!((stuck.pushed, stuck.attempts), (0, 1), "仍在待推、预算 +1");
    assert!(stuck.last_error.as_deref().is_some_and(|m| !m.is_empty()));
    m.assert_async().await;
    diverge.assert_async().await;
}

/// 退避时长口径（纯函数）：Retry-After 优先；缺失 500ms×2^(n-1) 指数 + 60s 上限。
#[tokio::test]
async fn backoff_delay_retry_after_first_then_exponential() {
    assert_eq!(
        backoff_delay(1, Some(7)),
        Duration::from_secs(7),
        "Retry-After 优先"
    );
    assert_eq!(backoff_delay(4, Some(7)), Duration::from_secs(7));
    assert_eq!(backoff_delay(1, None), Duration::from_millis(500));
    assert_eq!(backoff_delay(2, None), Duration::from_millis(1_000));
    assert_eq!(backoff_delay(3, None), Duration::from_millis(2_000));
    assert_eq!(backoff_delay(4, None), Duration::from_millis(4_000));
    assert_eq!(backoff_delay(7, None), Duration::from_millis(32_000));
    assert_eq!(
        backoff_delay(8, None),
        Duration::from_millis(60_000),
        "500ms×2^7=64s → 60s 上限钳制"
    );
    assert_eq!(backoff_delay(99, None), Duration::from_millis(60_000));
}

/// drain 真的睡眠 tokio::time（max_sleep 钳制后仍按退避时长睡满）。
#[tokio::test]
async fn drain_sleeps_real_time_clamped_by_max_sleep() {
    let mut server = mockito::Server::new_async().await;
    // 永久 500：三次 drain 内不成功（每次 1 次尝试 → attempts 1..3）。
    let m = server
        .mock("POST", "/api/learn/review/k1")
        .with_status(503)
        .with_header("content-type", "application/json")
        .with_body(String::from(
            "{\"code\":\"EXTERNAL\",\"message\":\"mock 503\"}",
        ))
        .expect(3)
        .create_async()
        .await;
    let client = logged_client(&server).await;
    let p = pool().await;
    outbox::enqueue(
        &p,
        &outbox::ReviewEnqueue {
            card_id: String::from("k1"),
            grade: 1,
            client_computed_ease: 245,
            client_computed_interval_days: 1,
            client_computed_due_at: String::from("2026-11-30T10:00:00.000Z"),
            graded_at: String::from("2026-11-29T10:00:00.000Z"),
            batch_id: String::from("b-sleep"),
        },
    )
    .await
    .unwrap();
    let clamp = Duration::from_millis(120);
    let started = std::time::Instant::now();
    for _ in 0..3 {
        let report = drain(&client, &p, clamp).await.expect("drain");
        assert_eq!(report.retried, 1);
    }
    let elapsed = started.elapsed();
    // 3 次 × clamp(120ms, 500ms)=120ms（未钳到 0）。
    assert!(
        elapsed >= Duration::from_millis(300),
        "应睡眠约 360ms，实测 {elapsed:?}"
    );
    let row = outbox::get(&p, 1).await.unwrap().unwrap();
    assert_eq!(row.attempts, 3);
    assert_eq!(row.pushed, 0, "预算内未转死信");
    m.assert_async().await;
}

/// 8 次后死信：attempts 达 OUTBOX_MAX_ATTEMPTS → pushed=-1（待人工），不再睡眠。
#[tokio::test]
async fn drain_dead_letters_after_eight_attempts() {
    let mut server = mockito::Server::new_async().await;
    let m = server
        .mock("POST", "/api/learn/review/k1")
        .with_status(500)
        .with_header("content-type", "application/json")
        .with_body(String::from(
            "{\"code\":\"INTERNAL_ERROR\",\"message\":\"mock 8x fail\"}",
        ))
        .expect(8)
        .create_async()
        .await;
    let client = logged_client(&server).await;
    let p = pool().await;
    outbox::enqueue(
        &p,
        &outbox::ReviewEnqueue {
            card_id: String::from("k1"),
            grade: 2,
            client_computed_ease: 250,
            client_computed_interval_days: 1,
            client_computed_due_at: String::from("2026-11-30T10:00:00.000Z"),
            graded_at: String::from("2026-11-29T10:00:00.000Z"),
            batch_id: String::from("b-dead"),
        },
    )
    .await
    .unwrap();
    for _ in 0..7 {
        drain(&client, &p, Duration::ZERO).await.expect("drain");
        let row = outbox::get(&p, 1).await.unwrap().unwrap();
        assert_eq!(row.pushed, 0, "前 7 次仍在重试预算内");
    }
    let report = drain(&client, &p, Duration::ZERO).await.expect("drain");
    assert_eq!(report.dead_lettered, 1);
    assert_eq!(report.retried, 1);
    let row = outbox::get(&p, 1).await.unwrap().unwrap();
    assert_eq!((row.pushed, row.attempts), (-1, 8));
    assert!(
        outbox::list_pending(&p, 10).await.unwrap().is_empty(),
        "死信不再待推"
    );
    m.assert_async().await;
}

/// 断点续复：重进同队列按 batch_id 排除已评卡（不重复出示）；新会话不复用批次。
#[tokio::test]
async fn resume_excludes_already_graded_in_batch() {
    let p = pool().await;
    seed_due(
        &p,
        &[
            card("k1", "d1", "2026-11-20T00:00:00.000Z"),
            card("k2", "d1", "2026-11-21T00:00:00.000Z"),
            card("k3", "d1", "2026-11-22T00:00:00.000Z"),
        ],
    )
    .await;
    // 本测试跨「open（真实 now 到期口径）→ grade → 再 open」步，两次 open 之间
    // 到期口径必须一致：grade 的评分时刻须用真实 Utc::now()（与 deck::list_due
    // 的 SQLite 'now' 同源），使 SM-2 重排后的 due_at = now+1d 恒晚于后续 open
    // 的真实 now——固定 fixed_now 会让本测试随真实时间推移必然失败（时间炸弹：
    // 真实 now 越过 fixed_now+interval 后已评卡重新到期）。本测试不断言 grade
    // 的 due/时间字符串（那些由 flip_grade_next_three_steps 以 fixed_now 钉死），
    // 故此处无确定性损失。
    let graded_at = Utc::now();
    let mut first = SessionQueue::open(&p, "u1", None).await.expect("open");
    first.grade(&p, 2, None, graded_at).await.expect("评 k1");
    first.advance();
    first.grade(&p, 1, None, graded_at).await.expect("评 k2");
    let batch = first.batch_id().to_string();
    assert_eq!(first.graded_count(), 2);

    // 同批复原：只剩 k3 未出示。
    let resumed = SessionQueue::resume(&p, "u1", None, &batch)
        .await
        .expect("resume");
    assert_eq!(resumed.batch_id(), batch, "复用原批次幂等键");
    assert_eq!(resumed.remaining_ids(), vec!["k3"], "已评卡不重复出示");

    // 换批次重进 = 新会话：已评卡因本地排期后移已不到期（评级即时生效），
    // 到期口径收敛到 k3；与原批次的差别由 batch_id 凭证体现（新 UUIDv4）。
    let fresh = SessionQueue::open(&p, "u1", None).await.expect("fresh");
    assert_ne!(fresh.batch_id(), batch, "新会话生成新 UUIDv4 批次");
    assert_eq!(
        fresh.remaining_ids(),
        vec!["k3"],
        "已评卡排期后移，不再到期（本地 SM-2 即时生效）"
    );
    assert_eq!(
        outbox::list_pending(&p, 100).await.unwrap().len(),
        2,
        "双写两条待推"
    );
}

/// 服务端到期批量兜底（limit 50 硬编码无游标）：只取 50，不冒充本地队列。
#[tokio::test]
async fn server_due_batch_respects_hardcoded_limit() {
    let mut server = mockito::Server::new_async().await;
    let items: Vec<serde_json::Value> = (0..60)
        .map(|i| {
            serde_json::json!({
                "id": format!("s{i}"), "deckId": "d1", "userId": "u1",
                "front": format!("面{i}"), "back": "背",
                "ease": 250, "intervalDays": 0,
                "dueAt": "2026-11-29T09:00:00",
                "createdAt": "2026-11-01T09:00:00"
            })
        })
        .collect();
    let m = server
        .mock("GET", "/api/learn/review")
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(envelope(serde_json::json!({"items": items, "count": 60})))
        .expect(1)
        .create_async()
        .await;
    let client = logged_client(&server).await;
    let batch = server_due_batch(&client).await.expect("server batch");
    assert_eq!(batch.len(), SERVER_DUE_LIMIT);
    assert_eq!(batch[0].id, "s0");
    m.assert_async().await;
}

/// 客户端 UUIDv4 形态与唯一性（version-4/variant 位 + 批量不碰撞）。
#[tokio::test]
async fn client_uuid_v4_shape_and_uniqueness() {
    let mut seen = HashSet::new();
    for _ in 0..2000 {
        let id = new_client_uuid_v4();
        assert_eq!(id.len(), 36, "{id}");
        let parts: Vec<&str> = id.split('-').collect();
        assert_eq!(
            parts.iter().map(|p| p.len()).collect::<Vec<_>>(),
            vec![8, 4, 4, 4, 12]
        );
        assert!(id.chars().all(|c| c.is_ascii_hexdigit() || c == '-'));
        assert!(parts[2].starts_with('4'), "version 4: {id}");
        assert!(
            matches!(parts[3].as_bytes()[0], b'8' | b'9' | b'a' | b'b'),
            "variant 10: {id}"
        );
        assert!(seen.insert(id), "UUID 不应碰撞");
    }
}

/// ISO 归一口径（毫秒 + Z，与 DB TXT_NOW 可比序）。
#[tokio::test]
async fn iso_utc_matches_db_txt_now_format() {
    assert_eq!(iso_utc(fixed_now()), "2026-11-29T10:00:00.000Z");
    assert_eq!(
        iso_utc(fixed_now() + CDuration::days(46)),
        "2027-01-14T10:00:00.000Z"
    );
}

async fn quick_check_ok(p: &SqlitePool) -> String {
    crate::db::quick_check(p).await.unwrap()
}

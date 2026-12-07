#![cfg(test)]
use super::super::pipeline::*;
use super::super::*;
use super::common::*;

#[tokio::test]
async fn collect_outbox_backoff_windows() {
    let p = pool().await;
    let fresh = enqueue_row(&p, "media_mark", "m0", "upsert", Some("{}"), 1).await;
    let a1 = enqueue_row(&p, "media_mark", "m1", "upsert", Some("{}"), 2).await;
    let a2 = enqueue_row(&p, "media_mark", "m2", "upsert", Some("{}"), 3).await;
    let a3 = enqueue_row(&p, "media_mark", "m3", "upsert", Some("{}"), 4).await;
    set_attempts(&p, a1, 1).await;
    set_attempts(&p, a2, 2).await;
    set_attempts(&p, a3, 3).await;
    let ids = |entries: &[OutboxEntry]| -> Vec<i64> { entries.iter().map(|e| e.id).collect() };
    let (entries, changes, force) = collect_outbox(&p, 1).await.expect("collect");
    assert_eq!(ids(&entries), vec![fresh]); // attempts>0 全在退避窗口内
    assert_eq!(changes.len(), 1);
    assert_eq!(changes[0].entity, "media_mark"); // 单数实体
    assert_eq!(changes[0].entity_id, "m0");
    assert!(!force);
    let (entries, _, _) = collect_outbox(&p, 2).await.expect("collect");
    assert_eq!(ids(&entries), vec![fresh, a1]);
    let (entries, _, _) = collect_outbox(&p, 10).await.expect("collect");
    assert_eq!(ids(&entries), vec![fresh, a1, a2]);
    let (entries, _, _) = collect_outbox(&p, 100).await.expect("collect");
    assert_eq!(ids(&entries), vec![fresh, a1, a2, a3]);
    let (entries, _, _) = collect_outbox(&p, 200).await.expect("collect");
    assert_eq!(ids(&entries), vec![fresh, a1, a2, a3]); // 200%2/%10/%100 皆 0
}

#[tokio::test]
async fn collect_outbox_force_flag_batches() {
    let p = pool().await;
    enqueue_row(&p, "media_mark", "m1", "upsert", Some("{}"), 1).await;
    enqueue_row(&p, "media_mark", "m2", "delete", None, 2).await;
    // 0001 预留列 force_flag（当前无生产者置位；测试直接置位验证批次合并）
    sqlx::query("UPDATE sync_outbox SET force_flag = 1 WHERE entity_id = 'm1'")
        .execute(&p)
        .await
        .expect("force");
    let (entries, changes, force) = collect_outbox(&p, 1).await.expect("collect");
    assert!(force, "批次内任一 force_flag 行 → 整批 force");
    assert_eq!(entries.len(), 2);
    assert_eq!(changes.len(), 2);
    // delete 墓碑 → 空对象 payload
    let del = changes.iter().find(|c| c.entity_id == "m2").expect("m2");
    assert_eq!(del.payload, serde_json::json!({}));
}

#[tokio::test]
async fn collect_outbox_skips_dead_lettered_rows() {
    let p = pool().await;
    let id = enqueue_row(&p, "media_mark", "m1", "upsert", Some("{}"), 1).await;
    sqlx::query("UPDATE sync_outbox SET pushed = -1 WHERE id = ?")
        .bind(id)
        .execute(&p)
        .await
        .expect("dead");
    let (entries, changes, _) = collect_outbox(&p, 1).await.expect("collect");
    assert!(
        entries.is_empty() && changes.is_empty(),
        "dead-letter 行不再推"
    );
}

// ---------- reject_reason_for：三分支 + unknown entity 特判 ----------

#[test]
fn reject_reason_for_precise_prefix_requires_colon() {
    let r = outbox_entry(1, "media_mark", "m1");
    let rejects = vec![String::from("media_mark/m10: conflict")];
    assert!(
        reject_reason_for(&r, &rejects).is_none(),
        "前缀相同但 id 不同且无冒号分界，不得误命中"
    );
    let rejects = vec![String::from("media_mark/m1: version conflict")];
    assert_eq!(
        reject_reason_for(&r, &rejects).map(String::as_str),
        Some("media_mark/m1: version conflict")
    );
}

#[test]
fn reject_reason_for_idless_forms() {
    // 复数遗留行按实体名归属（不卡批次）
    let legacy = outbox_entry(1, "media_marks", "m9");
    assert_eq!(
        reject_reason_for(&legacy, &[String::from("unknown entity: media_marks")])
            .map(String::as_str),
        Some("unknown entity: media_marks")
    );
    assert!(reject_reason_for(
        &outbox_entry(2, "media_mark", "m1"),
        &[String::from("unknown entity: media_marks")]
    )
    .is_none());
    // missing entity_id：本行 id 空才归属
    let empty = outbox_entry(3, "media_mark", "");
    assert_eq!(
        reject_reason_for(
            &empty,
            &[String::from("missing entity_id for entity: media_mark")]
        )
        .map(String::as_str),
        Some("missing entity_id for entity: media_mark")
    );
    assert!(reject_reason_for(
        &outbox_entry(4, "media_mark", "m1"),
        &[String::from("missing entity_id for entity: media_mark")]
    )
    .is_none());
    // 未命中 → None（视为已应用）
    assert!(reject_reason_for(
        &outbox_entry(5, "media_mark", "m1"),
        &[String::from("version: media_mark")] // 无冒号校验的伪前缀
    )
    .is_none());
}

#[test]
fn unknown_entity_special_case_predicate() {
    assert!(is_unknown_entity_reject(
        "unknown entity: media_mark",
        "media_mark"
    ));
    // 复数遗留同样算 unknown entity 特判（都不卡死批次）
    assert!(is_unknown_entity_reject(
        "unknown entity: media_marks",
        "media_marks"
    ));
    // 别的实体名的 unknown entity 不算本行特判
    assert!(!is_unknown_entity_reject(
        "unknown entity: media_marks",
        "media_mark"
    ));
    // 精确 reject（真校验类）不算
    assert!(!is_unknown_entity_reject(
        "media_mark/m1: version conflict",
        "media_mark"
    ));
    assert!(!is_unknown_entity_reject(
        "missing entity_id for entity: media_mark",
        "media_mark"
    ));
}

// ---------- mark_pushed 三分支 + mark_attempt dead-letter + unknown 特判 ----------

#[tokio::test]
async fn mark_pushed_applied_branch_marks_all_pushed() {
    let p = pool().await;
    let m1 = enqueue_row(&p, "media_mark", "m1", "upsert", Some("{}"), 1).await;
    let m2 = enqueue_row(&p, "media_mark", "m2", "upsert", Some("{}"), 2).await;
    let entries = vec![
        outbox_entry(m1, "media_mark", "m1"),
        outbox_entry(m2, "media_mark", "m2"),
    ];
    // applied>0 → 整批 pushed=1（第一分支）
    mark_pushed(
        &p,
        &entries,
        &push_resp(1, &["media_mark/m1: version conflict"]),
    )
    .await
    .expect("mark");
    assert_eq!(row_state(&p, m1).await.0, 1);
    assert_eq!(row_state(&p, m2).await.0, 1);
}

#[tokio::test]
async fn mark_pushed_empty_rejects_marks_all_pushed() {
    let p = pool().await;
    let m1 = enqueue_row(&p, "media_mark", "m1", "upsert", Some("{}"), 1).await;
    // rejects 空 → 整批 pushed=1（第二分支）
    mark_pushed(
        &p,
        &[outbox_entry(m1, "media_mark", "m1")],
        &push_resp(0, &[]),
    )
    .await
    .expect("mark");
    assert_eq!(row_state(&p, m1).await.0, 1);
}

#[tokio::test]
async fn mark_pushed_precise_reject_marks_attempt_others_pushed() {
    let p = pool().await;
    let m1 = enqueue_row(&p, "media_mark", "m1", "upsert", Some("{}"), 1).await;
    let m2 = enqueue_row(&p, "media_mark", "m2", "upsert", Some("{}"), 2).await;
    let entries = vec![
        outbox_entry(m1, "media_mark", "m1"),
        outbox_entry(m2, "media_mark", "m2"),
    ];
    // 第三分支：逐条分类——精确 reject → mark_attempt；未命中 → 视为已应用
    mark_pushed(
        &p,
        &entries,
        &push_resp(0, &["media_mark/m1: version conflict"]),
    )
    .await
    .expect("mark");
    let (pushed, attempts, err) = row_state(&p, m1).await;
    assert_eq!(pushed, 0);
    assert_eq!(attempts, 1);
    assert_eq!(err.as_deref(), Some("media_mark/m1: version conflict"));
    assert_eq!(
        row_state(&p, m2).await.0,
        1,
        "未命中 rejects 的行视为已应用"
    );
}

#[tokio::test]
async fn mark_attempt_dead_letters_after_eight() {
    let p = pool().await;
    let id = enqueue_row(&p, "media_mark", "m1", "upsert", Some("{}"), 1).await;
    for i in 0..8 {
        mark_attempt(&p, id, &format!("boom {i}"))
            .await
            .expect("attempt");
        if i < 7 {
            assert_eq!(row_state(&p, id).await.0, 0, "第 8 次前不得入 dead-letter");
        }
    }
    let (pushed, attempts, err) = row_state(&p, id).await;
    assert_eq!(pushed, -1, "attempts 累计 8 次 → dead-letter 待人工");
    assert_eq!(attempts, 8);
    assert_eq!(err.as_deref(), Some("boom 7"));
}

#[tokio::test]
async fn unknown_entity_row_stays_pending_across_pushes() {
    let p = pool().await;
    let id = enqueue_row(&p, "media_mark", "m1", "upsert", Some("{}"), 1).await;
    let entries = [outbox_entry(id, "media_mark", "m1")];
    // 连推三次：attempts 不动、last_error 记因、永驻 pending（等待服务端注册语义）
    for _ in 0..3 {
        mark_pushed(&p, &entries, &push_resp(0, &["unknown entity: media_mark"]))
            .await
            .expect("mark");
        let (pushed, attempts, err) = row_state(&p, id).await;
        assert_eq!(pushed, 0, "永驻 pending（不进 dead-letter）");
        assert_eq!(attempts, 0, "unknown entity 特判不动 attempts");
        assert_eq!(err.as_deref(), Some("unknown entity: media_mark"));
    }
}

// ---------- 游标：只增不回退 + full_resync 生命周期 ----------

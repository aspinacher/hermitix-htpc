#![cfg(test)]
#[allow(unused_imports)]
use super::super::outbox::*;
#[allow(unused_imports)]
use super::super::platform::*;
#[allow(unused_imports)]
use super::super::*;
#[allow(unused_imports)]
use super::common::*;
#[test]

fn profile_platform_filter_missing_fields_match() {
    assert!(profile_matches_local_platform(None, None));
    let (os, arch) = local_platform();
    assert!(profile_matches_local_platform(Some(&os), Some(&arch)));
    let foreign = if os == "windows" { "linux" } else { "windows" };
    assert!(!profile_matches_local_platform(Some(foreign), Some("x64")));
}

// ---------- collect_outbox：attempts 阶退避放行 + force 批次 ----------

#[tokio::test]
async fn collect_outbox_backoff_windows() {
    let p = pool().await;
    let fresh = enqueue_row(&p, "game", "g0", 0).await;
    let a1 = enqueue_row(&p, "game", "g1", 1).await;
    let a2 = enqueue_row(&p, "game", "g2", 2).await;
    let a3 = enqueue_row(&p, "game", "g3", 3).await;
    let ids = |rows: &[OutboxRow]| -> Vec<i64> { rows.iter().map(|r| r.id).collect() };
    let (rows, changes, force) = collect_outbox(&p, 1).await.expect("collect");
    assert_eq!(ids(&rows), vec![fresh]); // attempts>0 全在退避窗口内
    assert_eq!(changes.len(), 1);
    assert_eq!(changes[0].entity, "game"); // 单数白名单
    assert_eq!(changes[0].entity_id, "g0");
    assert!(!force);
    assert!(changes[0].updated_at.is_none()); // push 线不带
    let (rows, _, _) = collect_outbox(&p, 2).await.expect("collect");
    assert_eq!(ids(&rows), vec![fresh, a1]);
    let (rows, _, _) = collect_outbox(&p, 10).await.expect("collect");
    assert_eq!(ids(&rows), vec![fresh, a1, a2]);
    let (rows, _, _) = collect_outbox(&p, 100).await.expect("collect");
    assert_eq!(ids(&rows), vec![fresh, a1, a2, a3]);
    let (rows, _, _) = collect_outbox(&p, 200).await.expect("collect");
    assert_eq!(ids(&rows), vec![fresh, a1, a2, a3]); // 200%2==0 且 %10==0 且 %100==0
}

#[tokio::test]
async fn collect_outbox_force_flag_batches() {
    let p = pool().await;
    enqueue(&p, "game", "g1", "upsert", Some("{\"k\":1}"), 1, "0", true)
        .await
        .expect("enqueue");
    enqueue(&p, "tag", "t1", "upsert", None, 1, "0", false)
        .await
        .expect("enqueue");
    let (rows, changes, force) = collect_outbox(&p, 0).await.expect("collect");
    assert!(force, "批次内任一 force_flag 行 → 整批 force");
    assert_eq!(rows.len(), 2);
    assert_eq!(changes.iter().filter(|c| c.payload.is_none()).count(), 1);
}

// ---------- mark_pushed：rejects 三分支 + dead-letter ----------

#[tokio::test]
async fn reject_reason_for_precise_prefix_requires_colon() {
    let r = outbox_row(1, "game", "g1");
    let rejects = vec![String::from("game/g10: conflict")];
    assert!(
        reject_reason_for(&r, &rejects).is_none(),
        "前缀相同但 id 不同不得误命中"
    );
    let rejects = vec![String::from("game/g1: conflict")];
    assert_eq!(
        reject_reason_for(&r, &rejects).map(String::as_str),
        Some("game/g1: conflict")
    );
}

#[tokio::test]
async fn reject_reason_for_idless_forms() {
    let unknown_row = outbox_row(1, "games", "g1");
    assert_eq!(
        reject_reason_for(&unknown_row, &[String::from("unknown entity: games")])
            .map(String::as_str),
        Some("unknown entity: games")
    );
    assert!(reject_reason_for(
        &outbox_row(2, "game", "g1"),
        &[String::from("unknown entity: games")]
    )
    .is_none());
    let empty = outbox_row(3, "game", "");
    assert_eq!(
        reject_reason_for(
            &empty,
            &[String::from("missing entity_id for entity: game")]
        )
        .map(String::as_str),
        Some("missing entity_id for entity: game")
    );
    assert!(reject_reason_for(
        &outbox_row(4, "game", "g1"),
        &[String::from("missing entity_id for entity: game")]
    )
    .is_none());
}

#[tokio::test]
async fn mark_pushed_precise_reject_marks_attempt_others_pushed() {
    let p = pool().await;
    let g1 = enqueue_row(&p, "game", "g1", 0).await;
    let g2 = enqueue_row(&p, "game", "g2", 0).await;
    let rows = vec![outbox_row(g1, "game", "g1"), outbox_row(g2, "game", "g2")];
    let resp = PushResp {
        applied: 1,
        rejected: 1,
        rejects: vec![String::from("game/g1: version conflict")],
    };
    mark_pushed(&p, &rows, &resp).await.expect("mark");
    let (pushed, attempts, err) = row_state(&p, g1).await;
    assert_eq!(pushed, 0);
    assert_eq!(attempts, 1);
    assert_eq!(err.as_deref(), Some("game/g1: version conflict"));
    let (pushed, _, _) = row_state(&p, g2).await;
    assert_eq!(pushed, 1, "未命中 rejects 的行视为已应用（幂等重发无害）");
}

#[tokio::test]
async fn mark_pushed_unknown_entity_matches_by_entity_name() {
    let p = pool().await;
    let legacy = enqueue_row(&p, "games", "g9", 0).await; // 迁移前遗留复数行
    let ok = enqueue_row(&p, "game", "g1", 0).await;
    let rows = vec![
        outbox_row(legacy, "games", "g9"),
        outbox_row(ok, "game", "g1"),
    ];
    let resp = PushResp {
        applied: 1,
        rejected: 1,
        rejects: vec![String::from("unknown entity: games")],
    };
    mark_pushed(&p, &rows, &resp).await.expect("mark");
    let (pushed, attempts, _) = row_state(&p, legacy).await;
    assert_eq!(
        (pushed, attempts),
        (0, 1),
        "复数遗留行按实体名归属，不命中则永卡批次"
    );
    let (pushed, _, _) = row_state(&p, ok).await;
    assert_eq!(pushed, 1);
}

#[tokio::test]
async fn mark_pushed_empty_rejects_marks_all_pushed() {
    let p = pool().await;
    let id = enqueue_row(&p, "game", "g1", 0).await;
    let resp = PushResp {
        applied: 1,
        rejected: 0,
        rejects: Vec::new(),
    };
    mark_pushed(&p, &[outbox_row(id, "game", "g1")], &resp)
        .await
        .expect("mark");
    assert_eq!(row_state(&p, id).await.0, 1);
}

#[tokio::test]
async fn mark_attempt_dead_letters_after_eight() {
    let p = pool().await;
    let id = enqueue_row(&p, "game", "g1", 0).await;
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

// ---------- 游标：只增不回退 + full_resync ----------

#[tokio::test]
async fn write_cursor_is_monotonic() {
    let p = pool().await;
    assert_eq!(read_cursor(&p).await.expect("read"), (0, false));
    write_cursor(&p, 100).await.expect("w1");
    assert_eq!(read_cursor(&p).await.expect("read"), (100, false));
    write_cursor(&p, 50).await.expect("w2"); // MAX 兜底：只增不回退
    assert_eq!(read_cursor(&p).await.expect("read"), (100, false));
    write_cursor(&p, 150).await.expect("w3");
    assert_eq!(read_cursor(&p).await.expect("read"), (150, false));
}

#[tokio::test]
async fn full_resync_flag_lifecycle() {
    let p = pool().await;
    write_cursor(&p, 80).await.expect("w");
    request_resync(&p).await.expect("resync");
    let (cursor, full) = read_cursor(&p).await.expect("read");
    assert_eq!(cursor, 80, "游标不清零（只增不回退）");
    assert!(full, "full_resync=1 → 下一轮 cursor=0 拉快照");
    write_cursor(&p, 120).await.expect("w2");
    let (cursor, full) = read_cursor(&p).await.expect("read2");
    assert_eq!(cursor, 120);
    assert!(!full, "写入即视为全量重拉完成，清标志");
}

#[test]
fn should_full_resync_predicate() {
    assert!(should_full_resync(10, 5));
    assert!(!should_full_resync(0, 0), "首拉/全量模式不判定回退");
    assert!(!should_full_resync(10, 10));
    assert!(!should_full_resync(10, 20));
}

// ---------- apply：全量快照（camel→snake 桶归一 + 平台过滤 + 墓碑） ----------

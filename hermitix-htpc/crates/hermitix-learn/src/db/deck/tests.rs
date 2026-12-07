#![cfg(test)]
use super::card::*;
use super::link::*;
use super::member::*;
use super::repository::*;

use crate::db::run_migrations;
use sqlx::SqlitePool;

async fn pool() -> SqlitePool {
    let pool = crate::db::connect("sqlite::memory:").await.unwrap();
    run_migrations(&pool).await.unwrap();
    pool
}

fn deck(id: &str, deleted: bool) -> DeckRow {
    deck_as(id, "u1", deleted)
}

fn deck_as(id: &str, user_id: &str, deleted: bool) -> DeckRow {
    DeckRow {
        id: id.into(),
        user_id: user_id.into(),
        name: format!("卡组{id}"),
        description: None,
        visibility: "private".into(),
        server_rev: 0,
        deleted,
        deleted_at: None,
    }
}

fn card(id: &str, deck_id: &str, due: &str, deleted: bool) -> CardRow {
    card_as(id, deck_id, "u1", due, deleted)
}

fn card_as(id: &str, deck_id: &str, user_id: &str, due: &str, deleted: bool) -> CardRow {
    CardRow {
        id: id.into(),
        deck_id: deck_id.into(),
        user_id: user_id.into(),
        front: format!("正面{id}"),
        back: "背面".into(),
        tags_json: Some("[\"数学\"]".into()),
        lesson_id: None,
        // SM-2 初值：ease=250（2.50）、interval_days=0（建卡初值，服务端 POST cards 实证）。
        ease: 250,
        interval_days: 0,
        due_at: due.into(),
        lapses: 0,
        last_grade: None,
        last_reviewed_at: None,
        share_code: None,
        server_rev: 0,
        deleted,
        deleted_at: None,
    }
}

fn dm(id: &str, deck_id: &str, user_id: &str) -> DeckMemberRow {
    DeckMemberRow {
        id: id.into(),
        deck_id: deck_id.into(),
        user_id: user_id.into(),
        role: "owner".into(),
        status: "active".into(),
        invited_by: None,
        share_code: None,
        server_rev: 0,
    }
}

fn cdl(id: &str, card_id: &str, lesson_id: &str, sort: i64) -> CardDeckLinkRow {
    CardDeckLinkRow {
        id: id.into(),
        card_id: card_id.into(),
        lesson_id: lesson_id.into(),
        sort_index: sort,
        server_rev: 0,
    }
}

/// deck upsert roundtrip + 我的卡组排 deleted + tombstone 幂等。
#[tokio::test]
async fn deck_upsert_roundtrip_and_tombstone() {
    let pool = pool().await;
    let rows = vec![deck("d1", false), deck("d2", false), deck("d9", true)];
    assert_eq!(upsert_decks(&pool, &rows).await.unwrap(), 3);
    assert_eq!(upsert_decks(&pool, &rows).await.unwrap(), 3);
    let read = get_deck(&pool, "d1").await.unwrap().expect("应读到");
    assert_eq!(read, rows[0]);
    let mine = list_decks_by_user(&pool, "u1").await.unwrap();
    assert_eq!(
        mine.iter().map(|d| d.id.as_str()).collect::<Vec<_>>(),
        vec!["d1", "d2"],
        "排 deleted"
    );
    assert_eq!(tombstone_deck(&pool, "d1").await.unwrap(), 1);
    assert_eq!(list_decks_by_user(&pool, "u1").await.unwrap().len(), 1);
    assert_eq!(tombstone_deck(&pool, "d1").await.unwrap(), 0);
    // visibility 非法值被 DB CHECK 闭集拒收。
    let mut bad = deck("dz", false);
    bad.visibility = "public".into();
    assert!(upsert_decks(&pool, &[bad]).await.is_err());
    assert_eq!(upsert_decks(&pool, &[]).await.unwrap(), 0);
}

/// card upsert：SM-2 写列 roundtrip + ease 越界拒收（CHECK 130..350）+ tags_json 边界拒绝。
#[tokio::test]
async fn card_upsert_sm2_columns_and_guards() {
    let pool = pool().await;
    // 先 deck 后 card（镜像拉取顺序不变式：双属主过滤要求 deck 行在场）。
    assert_eq!(
        upsert_decks(&pool, &[deck("d1", false), deck("d2", false)])
            .await
            .unwrap(),
        2
    );
    let rows = vec![
        card("k1", "d1", "2026-11-01T00:00:00.000Z", false),
        card("k2", "d1", "2026-11-02T00:00:00.000Z", false),
        card("k9", "d2", "2026-11-03T00:00:00.000Z", true),
    ];
    assert_eq!(upsert_cards(&pool, &rows).await.unwrap(), 3);
    assert_eq!(upsert_cards(&pool, &rows).await.unwrap(), 3);
    // SM-2 写列全量回读（本地计算写入列口径）。
    let read = get_card(&pool, "k1").await.unwrap().expect("应读到");
    assert_eq!(read.ease, 250, "整型百分值×100=2.50");
    assert_eq!(read.interval_days, 0);
    assert_eq!(read.due_at, "2026-11-01T00:00:00.000Z");
    assert_eq!(read.tags_json.as_deref(), Some("[\"数学\"]"));
    // 卡组内列表：d1 两张存活（按 created_at，id 兜底）；排 deleted。
    let in_d1 = list_cards_by_deck(&pool, "u1", "d1").await.unwrap();
    assert_eq!(
        in_d1.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(),
        vec!["k1", "k2"]
    );
    // ease 越界被 DB CHECK(BETWEEN 130 AND 350) 拒收。
    let mut bad_ease = card("kz", "d1", "2026-11-05T00:00:00.000Z", false);
    bad_ease.ease = 999;
    assert!(upsert_cards(&pool, &[bad_ease]).await.is_err());
    // last_grade 越界（CHECK 0..3）拒收。
    let mut bad_grade = card("kg", "d1", "2026-11-06T00:00:00.000Z", false);
    bad_grade.last_grade = Some(4);
    assert!(upsert_cards(&pool, &[bad_grade]).await.is_err());
    // 非法 tags_json：边界拒绝、行不落库。
    let mut bad_tags = card("kt", "d1", "2026-11-07T00:00:00.000Z", false);
    bad_tags.tags_json = Some("{nope".into());
    assert!(upsert_cards(&pool, &[bad_tags]).await.is_err());
    assert!(get_card(&pool, "kt").await.unwrap().is_none());
    // due_at NOT NULL：缺列由 DB 拒收（bulk 显式传值，构造缺失走直接 SQL 佐证）。
    assert!(sqlx::query(
        "INSERT INTO card(id, deck_id, user_id, front, back, ease, interval_days, lapses) \
         VALUES('kx','d1','u1','f','b',250,0,0)"
    )
    .execute(&pool)
    .await
    .is_err());
    assert_eq!(upsert_cards(&pool, &[]).await.unwrap(), 0);
}

/// 读口属主隔离（D-BOO-01 同族客户端残口 RT-7 修复回归；镜像服务端双过滤）：
/// ① 本属主卡组照常全出（排他人残留卡 + tombstone）；
/// ② 换账号 stale 残留（他人卡组+他人卡）一律不可见（服务端 requireDeck 404 语义）；
/// ③ 共享成员壳（deck_member active viewer）不放大为卡可见（服务端成员读=404，
///    本地先行壳无跨属主卡语义，T-LEARN-05 零端点）。
#[tokio::test]
async fn list_cards_by_deck_scopes_owner_double_filter() {
    let pool = pool().await;
    assert_eq!(
        upsert_decks(
            &pool,
            &[deck_as("d1", "u1", false), deck_as("d2", "u2", false)]
        )
        .await
        .unwrap(),
        2
    );
    assert_eq!(
        upsert_cards(
            &pool,
            &[
                card_as("k1", "d1", "u1", "2026-11-01T00:00:00.000Z", false),
                card_as("k2", "d1", "u2", "2026-11-02T00:00:00.000Z", false), // 卡属主≠卡组属主残留
                card_as("k3", "d2", "u2", "2026-11-03T00:00:00.000Z", false),
                card_as("k9", "d1", "u1", "2026-11-04T00:00:00.000Z", true),
            ]
        )
        .await
        .unwrap(),
        4
    );
    // ① u1 读自己的 d1：仅属主为 u1 的存活卡（k2 他人残留被双过滤挡下，k9 tombstone 排除）。
    let mine = list_cards_by_deck(&pool, "u1", "d1").await.unwrap();
    assert_eq!(
        mine.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(),
        vec!["k1"],
        "card 属主 + deck 属主双过滤；tombstone 仍排"
    );
    // ② 换账号（u2）读 u1 的 d1：空（服务端口径 404，不泄存在性）。
    assert!(list_cards_by_deck(&pool, "u2", "d1")
        .await
        .unwrap()
        .is_empty());
    // ③ u2 是 d1 的 active 共享成员（本地先行壳）→ 仍空（成员读服务端即 404）。
    assert_eq!(
        upsert_deck_members(
            &pool,
            &[DeckMemberRow {
                id: "m1".into(),
                deck_id: "d1".into(),
                user_id: "u2".into(),
                role: "viewer".into(),
                status: "active".into(),
                invited_by: None,
                share_code: None,
                server_rev: 0,
            }]
        )
        .await
        .unwrap(),
        1
    );
    assert!(
        list_cards_by_deck(&pool, "u2", "d1")
            .await
            .unwrap()
            .is_empty(),
        "共享成员壳不放大为卡可见（无跨属主卡共享语义）"
    );
    // u2 读自己的 d2：正常照出（隔离不误伤本属主）。
    let theirs = list_cards_by_deck(&pool, "u2", "d2").await.unwrap();
    assert_eq!(
        theirs.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(),
        vec!["k3"]
    );
}

/// 按 id 可见读口（RT-11 补残：读口属主隔离 D-BOO-01 同族，镜像服务端
/// `GET cards/{id}` 404 语义）：① 本属主持有卡照出全列；② 他人卡
/// （卡属主≠当前用户）None；③ 卡组属主≠当前用户 None（含共享成员壳场景）；
/// ④ 卡组被 tombstone → None（deck 属主维度一并排）；⑤ 不存在 id → None。
#[tokio::test]
async fn get_card_visible_scopes_owner_double_filter() {
    let pool = pool().await;
    assert_eq!(
        upsert_decks(
            &pool,
            &[
                deck_as("d1", "u1", false),
                deck_as("d2", "u2", false),
                deck_as("d3", "u3", false),
            ]
        )
        .await
        .unwrap(),
        3
    );
    assert_eq!(
        upsert_cards(
            &pool,
            &[
                card_as("k1", "d1", "u1", "2026-11-01T00:00:00.000Z", false),
                card_as("k2", "d1", "u2", "2026-11-02T00:00:00.000Z", false), // 卡属主残留
                card_as("k3", "d2", "u2", "2026-11-03T00:00:00.000Z", false),
                card_as("k4", "d3", "u3", "2026-11-04T00:00:00.000Z", false),
            ]
        )
        .await
        .unwrap(),
        4
    );
    // ① u1 读自己的 k1：全列照出（SM-2 列/tags 原样）。
    let mine = get_card_visible(&pool, "u1", "k1")
        .await
        .unwrap()
        .expect("k1");
    assert_eq!(mine.front, "正面k1");
    assert_eq!(mine.ease, 250);
    assert_eq!(mine.tags_json.as_deref(), Some("[\"数学\"]"));
    // ② 他人卡（卡属主 u2 挂在 u1 的 d1 下）：None，不泄存在性。
    assert!(get_card_visible(&pool, "u1", "k2").await.unwrap().is_none());
    // ③ 卡组属主不匹配（u1 读 u2 的 d2 内 k3）：None。
    assert!(get_card_visible(&pool, "u1", "k3").await.unwrap().is_none());
    // ④ 卡组 tombstone（d3 → deleted）：即便卡属主是 u3 也 None。
    assert_eq!(
        upsert_decks(&pool, &[deck_as("d3", "u3", true)])
            .await
            .unwrap(),
        1
    );
    assert!(get_card_visible(&pool, "u3", "k4").await.unwrap().is_none());
    // ⑤ 不存在 id：None。
    assert!(get_card_visible(&pool, "u1", "ghost")
        .await
        .unwrap()
        .is_none());
}

/// 复习队列：due 到期升序 + 未来卡/已删卡排除 + 按卡组本地过滤（D-LEARN-01/02 兜底）。
#[tokio::test]
async fn due_queue_orders_filters_and_scopes() {
    let pool = pool().await;
    let rows = vec![
        card("k2", "d1", "2026-11-20T00:00:00.000Z", false),
        card("k1", "d1", "2026-11-10T00:00:00.000Z", false),
        card("k3", "d1", "2026-11-25T00:00:00.000Z", false),
        card("k4", "d2", "2026-11-11T00:00:00.000Z", false),
        card("k5", "d1", "2099-01-01T00:00:00.000Z", false),
        card("k6", "d1", "2026-11-12T00:00:00.000Z", true),
    ];
    assert_eq!(upsert_cards(&pool, &rows).await.unwrap(), 6);
    // 到期（due<=now）升序：k1 → k2 → k3；未来 k5 与 tombstone k6 排除；k4 属 d2。
    let due = list_due(&pool, "u1", 10).await.unwrap();
    assert_eq!(
        due.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(),
        vec!["k1", "k4", "k2", "k3"]
    );
    // limit 截断（单会话上限本地化）。
    assert_eq!(list_due(&pool, "u1", 2).await.unwrap().len(), 2);
    // D-LEARN-02：按卡组本地过滤（d1 内仅 k1/k2/k3，d2 的 k4 不入）。
    let in_d1 = list_due_in_deck(&pool, "u1", "d1", 10).await.unwrap();
    assert_eq!(
        in_d1.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(),
        vec!["k1", "k2", "k3"]
    );
    // 简报投影带 SM-2 调度列（复习会话渲染输入）。
    assert_eq!(in_d1[0].ease, 250);
    assert_eq!(in_d1[0].interval_days, 0);
    assert!(list_due(&pool, "ghost", 10).await.unwrap().is_empty());
    // tombstone k1 后队列前移。
    assert_eq!(tombstone_card(&pool, "k1").await.unwrap(), 1);
    let after = list_due(&pool, "u1", 10).await.unwrap();
    assert_eq!(after[0].id, "k4");
    assert_eq!(tombstone_card(&pool, "k1").await.unwrap(), 0);
}

/// deck_member upsert + 入组码查卡组 + uk_dm 拒收 + unlink 硬删。
#[tokio::test]
async fn deck_member_upsert_and_share_code() {
    let pool = pool().await;
    let mut with_code = dm("m2", "d1", "u2");
    with_code.share_code = Some("FAM-7K2".into());
    let rows = vec![dm("m1", "d1", "u1"), with_code];
    assert_eq!(upsert_deck_members(&pool, &rows).await.unwrap(), 2);
    assert_eq!(upsert_deck_members(&pool, &rows).await.unwrap(), 2);
    let read = get_deck_member(&pool, "m1").await.unwrap().expect("应读到");
    assert_eq!(read.role, "owner");
    assert_eq!(list_members_by_deck(&pool, "d1").await.unwrap().len(), 2);
    // 异 id 同 (deck_id, user_id)：uk_dm 拒收。
    assert!(upsert_deck_members(&pool, &[dm("m9", "d1", "u1")])
        .await
        .is_err());
    // 入组码查卡组（idx_dm_code：share_code 非空才索引）。
    let by_code = list_members_by_share_code(&pool, "FAM-7K2").await.unwrap();
    assert_eq!(by_code.len(), 1);
    assert_eq!(by_code[0].user_id, "u2");
    assert!(list_members_by_share_code(&pool, "GHOST")
        .await
        .unwrap()
        .is_empty());
    // unlink 硬删 + 幂等。
    assert_eq!(unlink_deck_member(&pool, "d1", "u2").await.unwrap(), 1);
    assert_eq!(unlink_deck_member(&pool, "d1", "u2").await.unwrap(), 0);
    assert_eq!(list_members_by_deck(&pool, "d1").await.unwrap().len(), 1);
    assert_eq!(upsert_deck_members(&pool, &[]).await.unwrap(), 0);
}

/// card_deck_link upsert：一卡挂多课时 + uk_cdl 拒收重复挂靠 + unlink。
#[tokio::test]
async fn card_deck_link_upsert_and_unlink() {
    let pool = pool().await;
    let rows = vec![
        cdl("x2", "k1", "l2", 20),
        cdl("x1", "k1", "l1", 10),
        cdl("x3", "k2", "l1", 10),
    ];
    assert_eq!(upsert_card_deck_links(&pool, &rows).await.unwrap(), 3);
    assert_eq!(upsert_card_deck_links(&pool, &rows).await.unwrap(), 3);
    // 一卡可挂多课时（0..1 的反面=挂靠关系多对一归一）。
    assert_eq!(list_links_by_card(&pool, "k1").await.unwrap().len(), 2);
    let by_lesson = list_links_by_lesson(&pool, "l1").await.unwrap();
    assert_eq!(
        by_lesson
            .iter()
            .map(|c| c.card_id.as_str())
            .collect::<Vec<_>>(),
        vec!["k1", "k2"]
    );
    // 异 id 同 (card_id, lesson_id)：uk_cdl 拒收。
    assert!(upsert_card_deck_links(&pool, &[cdl("x9", "k1", "l1", 10)])
        .await
        .is_err());
    // unlink + 幂等。
    assert_eq!(unlink_card_deck_link(&pool, "k1", "l1").await.unwrap(), 1);
    assert_eq!(unlink_card_deck_link(&pool, "k1", "l1").await.unwrap(), 0);
    assert_eq!(list_links_by_card(&pool, "k1").await.unwrap().len(), 1);
    // 摘挂靠后同行位可复用（同卡同课时的新联结行）。
    assert_eq!(
        upsert_card_deck_links(&pool, &[cdl("x9", "k1", "l1", 10)])
            .await
            .unwrap(),
        1
    );
    assert_eq!(upsert_card_deck_links(&pool, &[]).await.unwrap(), 0);
}

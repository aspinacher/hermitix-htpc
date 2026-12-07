#![cfg(test)]
#[allow(unused_imports)]
use super::*;
#[allow(unused_imports)]
use crate::client::{LearnClient, LearnError};
#[allow(unused_imports)]
use crate::db::deck::{self, CardRow};
#[allow(unused_imports)]
use crate::decks::{current_user_id, db_err};
#[allow(unused_imports)]
use hermitix_net::Queue;
#[allow(unused_imports)]
use serde::{Deserialize, Serialize};
#[allow(unused_imports)]
use serde_json::json;

#[allow(unused_imports)]
use super::*;
#[allow(unused_imports)]
use crate::db::{connect, run_migrations};
#[allow(unused_imports)]
use hermitix_net::UserInfo;
#[allow(unused_imports)]
use sqlx::SqlitePool;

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

/// deck 行夹具（属主 u1；卡片镜像读口要求 deck 行在场=镜像拉取顺序先 deck 后 card，
/// RT-7 双属主过滤回归不变式）。
fn deck_row(id: &str) -> crate::db::deck::DeckRow {
    crate::db::deck::DeckRow {
        id: id.into(),
        user_id: String::from("u1"),
        name: format!("卡组{id}"),
        description: None,
        visibility: String::from("private"),
        server_rev: 0,
        deleted: false,
        deleted_at: None,
    }
}

fn card_row(id: &str, deck_id: &str, front: &str, back: &str) -> CardRow {
    CardRow {
        id: id.into(),
        deck_id: deck_id.into(),
        user_id: String::from("u1"),
        front: front.into(),
        back: back.into(),
        tags_json: None,
        lesson_id: None,
        ease: 250,
        interval_days: 0,
        due_at: String::from("2026-11-29T09:00:00.000Z"),
        lapses: 0,
        last_grade: None,
        last_reviewed_at: None,
        share_code: None,
        server_rev: 0,
        deleted: false,
        deleted_at: None,
    }
}

fn card_dto(id: &str, deck_id: &str, user_id: &str, front: &str, back: &str) -> serde_json::Value {
    serde_json::json!({
        "id": id,
        "deckId": deck_id,
        "userId": user_id,
        "front": front,
        "back": back,
        "ease": 250,
        "intervalDays": 0,
        "dueAt": "2026-11-29T09:00:00.000Z",
        "createdAt": "2026-11-01T09:00:00"
    })
}

fn envelope(data: serde_json::Value) -> String {
    serde_json::json!({"code":"ok","message":"","traceId":"t-cards","data":data}).to_string()
}

/// GET cards 刷新 + 本地优先 + 非本用户防御性过滤（服务端行入镜、本地行保留）。
#[tokio::test]
async fn card_list_refreshes_local_first() {
    let mut server = mockito::Server::new_async().await;
    let m = server
        .mock("GET", "/api/learn/decks/d1/cards")
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(envelope(serde_json::json!([
            card_dto("c9", "d1", "u1", "服务端卡面", "服务端卡背"),
            card_dto("c8", "d1", "u2", "别人的卡", "别人的背")
        ])))
        .expect(1)
        .create_async()
        .await;
    let client = logged_client(&server).await;
    let p = pool().await;
    // 先 deck 后 card（镜像拉取顺序不变式：cards refresh 只 upsert 卡不建卡组行）。
    deck::upsert_decks(&p, &[deck_row("d1")]).await.unwrap();
    // 本地 199 行（含服务端没有的）+ 服务端 2 行（1 行属 u2 被防御性过滤）。
    let locals: Vec<CardRow> = (0..199)
        .map(|i| card_row(&format!("x{i}"), "d1", &format!("本地{i}"), "背"))
        .collect();
    deck::upsert_cards(&p, &locals).await.unwrap();
    let rows = list(&client, &p, "d1").await.expect("list");
    assert_eq!(rows.len(), 200, "199 本地 + c9（c8 属 u2 过滤）");
    let server_row = rows.iter().find(|c| c.id == "c9").expect("c9 应入镜");
    assert_eq!(server_row.front, "服务端卡面");
    assert_eq!(server_row.ease, 250);
    assert!(!rows.iter().any(|c| c.id == "c8"), "非本用户卡片防御性过滤");
    assert!(rows.iter().any(|c| c.id == "x0"), "本地行保留");
    m.assert_async().await;
}

/// cap=200 上限保护（本地 205 行、服务端空列表 → 保留最早 200，截断尾部）。
#[tokio::test]
async fn card_list_caps_at_200() {
    let mut server = mockito::Server::new_async().await;
    let m = server
        .mock("GET", "/api/learn/decks/d1/cards")
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(envelope(serde_json::json!([])))
        .expect(1)
        .create_async()
        .await;
    let client = logged_client(&server).await;
    let p = pool().await;
    deck::upsert_decks(&p, &[deck_row("d1")]).await.unwrap();
    let locals: Vec<CardRow> = (0..205)
        .map(|i| card_row(&format!("x{i}"), "d1", &format!("本地{i}"), "背"))
        .collect();
    deck::upsert_cards(&p, &locals).await.unwrap();
    let rows = list(&client, &p, "d1").await.expect("list");
    assert_eq!(rows.len(), LIST_CAP);
    assert_eq!(rows[0].id, "x0", "created_at 同毫秒时 id 字典序稳定");
    // 字典序下 x95..x99 排尾（共 205 行截 5 行）。
    for id in ["x95", "x96", "x97", "x98", "x99"] {
        assert!(!rows.iter().any(|c| c.id == id), "{id} 应被 cap 截断");
    }
    m.assert_async().await;
}

/// POST cards 回 Card 实体（含 SM-2 初值 250/0/due_at=now）→ 本地镜像。
#[tokio::test]
async fn card_create_mirrors_entity_with_sm2_init() {
    let mut server = mockito::Server::new_async().await;
    let m = server
        .mock("POST", "/api/learn/decks/d1/cards")
        .with_status(200)
        .with_header("content-type", "application/json")
        .match_body(mockito::Matcher::PartialJson(serde_json::json!({
            "front": "正面", "back": "背面"
        })))
        .with_body(envelope(card_dto("c9", "d1", "u1", "正面", "背面")))
        .expect(1)
        .create_async()
        .await;
    let client = logged_client(&server).await;
    let p = pool().await;
    let row = create(&client, &p, "d1", " 正面 ", "背面\t")
        .await
        .expect("create");
    assert_eq!(row.id, "c9");
    assert_eq!(row.deck_id, "d1");
    assert_eq!(row.user_id, "u1");
    assert_eq!(row.front, "正面", "首尾空白本地去净（服务端同收 trim 值）");
    assert_eq!(row.back, "背面");
    assert_eq!(
        (row.ease, row.interval_days),
        (250, 0),
        "SM-2 初值随实体镜像"
    );
    assert_eq!(row.due_at, "2026-11-29T09:00:00.000Z");
    m.assert_async().await;
}

/// PUT cards 非实体 ack updated:true → 本地仅覆写 front/back，调度列不动。
#[tokio::test]
async fn card_update_ack_true_updates_text_only() {
    let mut server = mockito::Server::new_async().await;
    let m = server
        .mock("PUT", "/api/learn/cards/c1")
        .with_status(200)
        .with_header("content-type", "application/json")
        .match_body(mockito::Matcher::PartialJson(serde_json::json!({
            "front": "新面", "back": "新背"
        })))
        .with_body(envelope(serde_json::json!({"id":"c1","updated":true})))
        .expect(1)
        .create_async()
        .await;
    let client = logged_client(&server).await;
    let p = pool().await;
    let mut seed = card_row("c1", "d1", "旧面", "旧背");
    seed.ease = 260;
    seed.due_at = String::from("2099-01-01T00:00:00.000Z");
    deck::upsert_cards(&p, &[seed]).await.unwrap();
    let row = update(&client, &p, "c1", " 新面 ", " 新背 ")
        .await
        .expect("update");
    assert_eq!(row.front, "新面");
    assert_eq!(row.back, "新背");
    assert_eq!(
        (row.ease, row.interval_days),
        (260, 0),
        "SM-2 列不被编辑回退"
    );
    assert_eq!(row.due_at, "2099-01-01T00:00:00.000Z");
    m.assert_async().await;
}

/// PUT ack updated=false → Conflict（服务端未确认，本地零改）。
#[tokio::test]
async fn card_update_ack_false_conflicts() {
    let mut server = mockito::Server::new_async().await;
    let m = server
        .mock("PUT", "/api/learn/cards/c1")
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(envelope(serde_json::json!({"id":"c1","updated":false})))
        .expect(1)
        .create_async()
        .await;
    let client = logged_client(&server).await;
    let p = pool().await;
    deck::upsert_cards(&p, &[card_row("c1", "d1", "旧面", "旧背")])
        .await
        .unwrap();
    let err = update(&client, &p, "c1", "新面", "新背")
        .await
        .expect_err("应冲突");
    assert!(matches!(err, LearnError::Conflict(_)), "{err:?}");
    let row = deck::get_card(&p, "c1").await.unwrap().unwrap();
    assert_eq!(row.front, "旧面", "本地零改");
    m.assert_async().await;
}

/// DELETE 204 无体 → 本地 tombstone（D-LEARN-03 硬删 UI 30 天兜底）。
#[tokio::test]
async fn card_delete_204_tombstones_locally() {
    let mut server = mockito::Server::new_async().await;
    let m = server
        .mock("DELETE", "/api/learn/cards/c1")
        .with_status(204)
        .expect(1)
        .create_async()
        .await;
    let client = logged_client(&server).await;
    let p = pool().await;
    deck::upsert_cards(&p, &[card_row("c1", "d1", "面", "背")])
        .await
        .unwrap();
    delete(&client, &p, "c1").await.expect("delete");
    let row = deck::get_card(&p, "c1").await.unwrap().unwrap();
    assert!(row.deleted, "本地 tombstone");
    assert!(deck::list_cards_by_deck(&p, "u1", "d1")
        .await
        .unwrap()
        .is_empty());
    m.assert_async().await;
}

/// front/back 长度与空值本地前置拦截（不等服务端报错；未发起 HTTP）。
#[tokio::test]
async fn card_text_length_guard_rejects_without_http() {
    let server = mockito::Server::new_async().await;
    let client = logged_client(&server).await;
    let p = pool().await;
    // 空值两侧。
    let err = create(&client, &p, "d1", "  ", "背")
        .await
        .expect_err("空卡面应拒");
    assert!(
        matches!(err, LearnError::Validation(ref m) if m.contains("卡面不能为空")),
        "{err:?}"
    );
    let err = create(&client, &p, "d1", "面", "")
        .await
        .expect_err("空卡背应拒");
    assert!(
        matches!(err, LearnError::Validation(ref m) if m.contains("卡背不能为空")),
        "{err:?}"
    );
    // front 恰 1000 字符通过校验（不发起 HTTP 前的本地闸）；1001 拒。
    let ok_front = "面".repeat(FRONT_MAX);
    let (f, _) = validate_card_text(&ok_front, "背").expect("恰 1000 放行");
    assert_eq!(f.chars().count(), FRONT_MAX);
    let over_front = "面".repeat(FRONT_MAX + 1);
    let err = validate_card_text(&over_front, "背").expect_err("超限应拒");
    assert!(
        matches!(err, LearnError::Validation(ref m) if m.contains("卡面不超过")),
        "{err:?}"
    );
    // 多字节按 chars 计（1000 汉字=3000 字节也不误判）。
    let cjk = "汉".repeat(FRONT_MAX);
    assert!(validate_card_text(&cjk, "背").is_ok(), "chars 计数非字节");
    let over_back = "背".repeat(BACK_MAX + 1);
    let err = validate_card_text("面", &over_back).expect_err("back 超限应拒");
    assert!(
        matches!(err, LearnError::Validation(ref m) if m.contains("卡背不超过")),
        "{err:?}"
    );
}

/// 导入解析：成功行/失败行按 1 起始行号定位（空行跳过）。
#[tokio::test]
async fn import_parse_locations_errors_and_ok_rows() {
    let over = "面".repeat(FRONT_MAX + 1);
    let text = format!("问\t答\n\n缺制表符\n{over}\t背\n   \ngood\tgood2\n末行\t尾");
    let (rows, errors) = parse_import(&text);
    assert_eq!(rows.len(), 3, "行 1/6/7 成功（空行跳过）");
    assert_eq!(rows[0].line, 1);
    assert_eq!(
        (rows[0].front.as_str(), rows[0].back.as_str()),
        ("问", "答")
    );
    assert_eq!(rows[1].line, 6);
    assert_eq!(
        (rows[1].front.as_str(), rows[1].back.as_str()),
        ("good", "good2")
    );
    assert_eq!(rows[2].line, 7);
    assert_eq!(
        (rows[2].front.as_str(), rows[2].back.as_str()),
        ("末行", "尾")
    );
    assert_eq!(errors.len(), 2, "行 3 缺分隔、行 4 超限");
    assert_eq!(errors[0].line, 3);
    assert!(errors[0].reason.contains("制表符"));
    assert_eq!(errors[1].line, 4);
    assert!(errors[1].reason.contains("卡面不超过"));
}

/// 批量导入逐条 POST（三条独立 mock，match_body 校验入参、回包各带唯一 id）
/// + 失败行随结果回传不阻断。
#[tokio::test]
async fn import_cards_posts_each_row_and_reports_errors() {
    let mut server = mockito::Server::new_async().await;
    for (n, id) in [("1", "n1"), ("2", "n2"), ("3", "n3")] {
        server
            .mock("POST", "/api/learn/decks/d1/cards")
            .with_status(200)
            .with_header("content-type", "application/json")
            .match_body(mockito::Matcher::PartialJson(serde_json::json!({
                "front": format!("问{n}"), "back": format!("答{n}")
            })))
            .with_body(envelope(card_dto(
                id,
                "d1",
                "u1",
                &format!("问{n}"),
                &format!("答{n}"),
            )))
            .expect(1)
            .create_async()
            .await;
    }
    let client = logged_client(&server).await;
    let p = pool().await;
    deck::upsert_decks(&p, &[deck_row("d1")]).await.unwrap();
    let (created, errors) = import_cards(
        &client,
        &p,
        "d1",
        "问1\t答1\n问2\t答2\n问3\t答3\n坏行无分隔\n",
    )
    .await
    .expect("import");
    assert_eq!(created, 3);
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].line, 4, "失败行号定位");
    assert_eq!(
        deck::list_cards_by_deck(&p, "u1", "d1")
            .await
            .unwrap()
            .len(),
        3
    );
}

/// 搜索：LIKE 通配符按字面（escape）；front/back 双列模糊；tombstone 不出。
#[tokio::test]
async fn card_search_escapes_like_wildcards() {
    // 纯函数：转义表。
    assert_eq!(escape_like("100%"), "100\\%");
    assert_eq!(escape_like("a_b"), "a\\_b");
    assert_eq!(escape_like("c\\d"), "c\\\\d");
    assert_eq!(escape_like("普通词"), "普通词");
    let p = pool().await;
    deck::upsert_cards(
        &p,
        &[
            card_row("r1", "d1", "利率 100% 计算", "背"),
            card_row("r2", "d1", "下划线_测试", "背"),
            card_row("r3", "d1", "无关", "keyword-目标在这里"),
        ],
    )
    .await
    .unwrap();
    // 字面 100% 只命中 r1（若未转义 % 会匹配全部）。
    let rows = search(&p, "u1", "100%").await.unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].id, "r1");
    // 字面 _ 只命中 r2。
    let rows = search(&p, "u1", "下划线_").await.unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].id, "r2");
    // back 列命中 r3；大小写不敏感（SQLite LIKE 对 ASCII 大小写不敏感）。
    let rows = search(&p, "u1", "keyword").await.unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].id, "r3");
    // 空关键词不查库。
    assert!(search(&p, "u1", "   ").await.unwrap().is_empty());
    // tombstone 行不出。
    deck::tombstone_card(&p, "r1").await.unwrap();
    assert!(search(&p, "u1", "100%").await.unwrap().is_empty());
}

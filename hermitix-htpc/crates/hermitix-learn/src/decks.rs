//! decks（M5-c，LRN-11/17）：卡组管理业务层（建/改名/删/排序 + 列表上限保护 + 共享成员本地可见性）。
//!
//! 契约锚（docs/交付方案/领域细分/学习领域/契约盘点.md，11 路由全 Host 信封全 Bearer）：
//! - GET/POST /api/learn/decks（列表/创建）；PUT/DELETE /api/learn/decks/{id}（改名/删除）。
//! - **D-LEARN-03 写路由非实体包**：POST 回 `{id,name}`、PUT 回 `{id,updated:true}`
//!   （无 LWW 仲裁字段）→ 本地乐观更新补齐 mirror；DELETE 为 **204 无体**（Ok(None)），
//!   服务端硬删无回收站 → 本地 tombstone 仅 UI 层 30 天兜底，不做可恢复假闭环。
//! - G3 列表无分页：客户端上限保护 cap=200（游标/上限 200 下拉分页语义由 UI 层持，
//!   本模块提供 cap 后的稳定排序快照）。
//! - G2 共享（deck 无服务端共享端点，Must 带阻塞）：本期只做**本地先行逻辑**——
//!   deck_member upsert/列成员/可见性过滤 + 单测（可单测验收），服务端扩展就绪前不宣称线上共享。
//! - LRN-17/18 指派可见性同 G2：本地逻辑先行（deck_member 投影），无端点可拉。
//!
//! 镜像落地：db::deck（upsert_decks/get_deck/list_decks_by_user/tombstone_deck）。
//! 缓存优先读（list 先本地后服务端刷新，同 vision timeline 口径：离线可读、重连收敛）。
//! 验收（LRN-11）：增删改名 ≤1s 生效（本地乐观+后台刷新）；删除软删 30 天 UI 兜底。

use std::collections::HashSet;

use hermitix_net::{Queue, UserInfo};
use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;

use crate::client::{LearnClient, LearnError};
use crate::db::deck::{self, DeckMemberRow, DeckRow};

/// G3/T-LEARN-02 列表上限保护（服务端全量无分页 → 客户端 cap；UI 层持下拉分页语义）。
pub const LIST_CAP: usize = 200;

/// db 错误 → LearnError（DB 层失败归一 Internal，透传原文供排障；vision 同口径）。
pub fn db_err(e: sqlx::Error) -> LearnError {
    LearnError::Internal(format!("learn db: {e}"))
}

/// 当前登录用户 id（TokenStore 快照=user_id 来源；未登录 → Validation，不透出网络细节）。
pub async fn current_user_id(client: &LearnClient) -> Result<String, LearnError> {
    client
        .tokens()
        .user()
        .await
        .map(|u: UserInfo| u.user_id)
        .ok_or_else(|| LearnError::Validation(String::from("未登录，无法确定用户")))
}

/// 卡组名本地前置校验（服务端 POST/PUT decks 均校验 name 非空 400，盘点 §3；
/// 客户端先行收敛省一次必败往返）。
pub fn validate_name(name: &str) -> Result<String, LearnError> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err(LearnError::Validation(String::from("卡组名不能为空")));
    }
    Ok(trimmed.to_string())
}

/// cap 截断（纯函数：稳定排序快照后的上限保护；测试直接喂超长序列）。
pub fn cap_decks(rows: Vec<DeckRow>) -> Vec<DeckRow> {
    rows.into_iter().take(LIST_CAP).collect()
}

/// Deck DTO（盘点 §3：`Deck{id,userId,name,createdAt}` camelCase 平铺；
/// createdAt 服务端 LocalDateTime 无时区（T-LEARN-04），本地不投影——created_at 由 DB 自管）。
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeckDto {
    pub id: String,
    pub user_id: String,
    pub name: String,
    #[serde(default)]
    pub created_at: Option<String>,
}

/// POST decks 非实体回包（D-LEARN-03：`{id,name}`，无 updated_at/rev 仲裁字段）。
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct DeckCreatedDto {
    pub id: String,
    pub name: String,
}

/// PUT decks/{id} 非实体回包（D-LEARN-03：`{id,updated:true}`）。
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct DeckUpdatedDto {
    pub id: String,
    pub updated: bool,
}

/// POST/PUT 请求体（{name}；json! 宏序列化，禁拼串）。
#[derive(Debug, Serialize)]
pub struct DeckNameBody {
    pub name: String,
}

/// DeckDto → 镜像行（本地不回滚语义，同 vision `to_row` 家族口径）：
/// 服务端三列（id/user_id/name）整体覆写；本地列（description/visibility/deleted/deleted_at）
/// 服务端不承载（V1 三表仅 created_at，D-LEARN-03）→ 保留既有本地值，新行落私有默认。
pub fn deck_from_dto(dto: &DeckDto, existing: Option<&DeckRow>) -> DeckRow {
    let mut row = existing.cloned().unwrap_or_else(|| DeckRow {
        id: dto.id.clone(),
        user_id: dto.user_id.clone(),
        name: dto.name.clone(),
        description: None,
        visibility: String::from("private"),
        server_rev: 0,
        deleted: false,
        deleted_at: None,
    });
    row.id = dto.id.clone();
    row.user_id = dto.user_id.clone();
    row.name = dto.name.clone();
    row
}

/// 服务端刷新（GET decks 全量 → 逐 DTO 读既有行保本地列 → 整批 upsert）。
/// 返回 upsert 行数；网络错误上抛（调用方 list 决定离线兜底）。
pub async fn refresh(
    client: &LearnClient,
    pool: &SqlitePool,
    user_id: &str,
) -> Result<usize, LearnError> {
    let dtos: Vec<DeckDto> = client.get("/api/learn/decks", Queue::Interactive).await?;
    let mut rows: Vec<DeckRow> = Vec::with_capacity(dtos.len());
    for dto in &dtos {
        // 只收本用户的 deck（服务端 listByUser 已按 user_id 过滤；防御性再过滤）。
        if dto.user_id != user_id {
            continue;
        }
        let existing = deck::get_deck(pool, &dto.id).await.map_err(db_err)?;
        rows.push(deck_from_dto(dto, existing.as_ref()));
    }
    if rows.is_empty() {
        return Ok(0);
    }
    let n = deck::upsert_decks(pool, &rows).await.map_err(db_err)?;
    Ok(n as usize)
}

/// LRN-11 卡组列表（缓存优先读：先本地后服务端刷新；刷新失败=离线可读，本地快照照出）。
/// cap=200 上限保护（G3）。
pub async fn list(client: &LearnClient, pool: &SqlitePool) -> Result<Vec<DeckRow>, LearnError> {
    let user_id = current_user_id(client).await?;
    // 离线可读口径：刷新失败不阻塞本地读（重连后自然收敛）。
    if let Err(e) = refresh(client, pool, &user_id).await {
        eprintln!("[learn-decks] refresh skipped: {e}");
    }
    let rows = deck::list_decks_by_user(pool, &user_id)
        .await
        .map_err(db_err)?;
    Ok(cap_decks(rows))
}

/// LRN-11 建卡组（本地乐观：POST 成功即落本地行，UI ≤1s 生效；失败上抛不落库）。
pub async fn create(
    client: &LearnClient,
    pool: &SqlitePool,
    name: &str,
) -> Result<DeckRow, LearnError> {
    let name = validate_name(name)?;
    let user_id = current_user_id(client).await?;
    let created: DeckCreatedDto = client
        .post_json(
            "/api/learn/decks",
            &DeckNameBody { name: name.clone() },
            Queue::Interactive,
        )
        .await?;
    // 非实体回包 {id,name} → 本地乐观行补齐（D-LEARN-03：无 LWW 仲裁字段，本地自管）。
    let row = DeckRow {
        id: created.id,
        user_id,
        name: created.name,
        description: None,
        visibility: String::from("private"),
        server_rev: 0,
        deleted: false,
        deleted_at: None,
    };
    deck::upsert_decks(pool, std::slice::from_ref(&row))
        .await
        .map_err(db_err)?;
    Ok(row)
}

/// LRN-11 改名（PUT 回 {id,updated:true} 非实体 → 本地读-改-写乐观更新；
/// 本地无行时按回包 id + 当前用户补建最小行）。
pub async fn rename(
    client: &LearnClient,
    pool: &SqlitePool,
    id: &str,
    name: &str,
) -> Result<DeckRow, LearnError> {
    let name = validate_name(name)?;
    let user_id = current_user_id(client).await?;
    let ack: DeckUpdatedDto = client
        .put_json(
            &format!("/api/learn/decks/{id}"),
            &DeckNameBody { name: name.clone() },
            Queue::Interactive,
        )
        .await?;
    if !ack.updated {
        return Err(LearnError::Conflict(String::from(
            "服务端未确认改名，请刷新重试",
        )));
    }
    let mut row = deck::get_deck(pool, &ack.id)
        .await
        .map_err(db_err)?
        .unwrap_or(DeckRow {
            id: ack.id.clone(),
            user_id: user_id.clone(),
            name: name.clone(),
            description: None,
            visibility: String::from("private"),
            server_rev: 0,
            deleted: false,
            deleted_at: None,
        });
    row.name = name;
    deck::upsert_decks(pool, std::slice::from_ref(&row))
        .await
        .map_err(db_err)?;
    Ok(row)
}

/// LRN-11 删卡组（DELETE 204 无体，D-LEARN-03 服务端硬删无回收站 →
/// 本地 tombstone 仅 UI 层 30 天兜底，不做可恢复假闭环；卡片本地级联 tombstone 同步兜底）。
///
/// 204 带内信号兜底：net Host 信封路径（`parse_host_envelope`）对空 2xx 体未按 Raw
/// 同款归一 `Value::Null`（`parse_raw_envelope` 才有空体分支，hermitix-net 缺口，
/// 业务层禁改他人文件→上报主理人），204 落 `Internal("（HTTP 204）")`。本模块按该
/// **精确文案**识别 204 无体（与 client `delete_req` 的 Decode 分支互补：net 归一后
/// 走 Ok(None)，归一前走本兜底）；其余 Internal 一律上抛——禁把真错判成删除成功。
pub async fn delete(client: &LearnClient, pool: &SqlitePool, id: &str) -> Result<(), LearnError> {
    let _user_id = current_user_id(client).await?;
    let resp: Option<serde_json::Value> = match client
        .delete_req(&format!("/api/learn/decks/{id}"), Queue::Interactive)
        .await
    {
        Ok(v) => v,
        // net Host 204 缺口兜底（精确文案匹配；服务端硬删=204 无体是唯一成功回包）。
        Err(LearnError::Internal(ref m)) if m == "（HTTP 204）" => None,
        Err(e) => return Err(e),
    };
    if resp.is_some() {
        // 双形态兜底：服务端后续若有体回包时按 Value 承接，本版 204 恒 None。
        return Err(LearnError::Conflict(String::from("删除回包非预期，请刷新")));
    }
    // 本地级联：先卡片后 deck（同事务，UI 30 天兜底一致性）。
    let mut tx = pool.begin().await.map_err(db_err)?;
    let cards = deck::list_cards_by_deck(&mut *tx, id)
        .await
        .map_err(db_err)?;
    for card in &cards {
        deck::tombstone_card(&mut *tx, &card.id)
            .await
            .map_err(db_err)?;
    }
    deck::tombstone_deck(&mut *tx, id).await.map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    Ok(())
}

// ====== G2 家庭共享（deck 无服务端共享端点，Must 带阻塞）：本地先行逻辑 ======
// 口径：deck_member upsert/列成员/可见性过滤全部本地可单测；服务端扩展就绪前
// 不宣称线上共享（不挂课程 Must 制造假进度）。入队出队仅动本地联结表，
// 与 sync_outbox 无关（服务端零端点，无写意图可登记）。

/// 入组/改角色（本地先行；uk_dm 幂等锚由 db 层唯一索引保证）。
pub async fn upsert_member(pool: &SqlitePool, row: &DeckMemberRow) -> Result<(), LearnError> {
    deck::upsert_deck_members(pool, std::slice::from_ref(row))
        .await
        .map_err(db_err)?;
    Ok(())
}

/// 列成员（按 deck_id；db 层按 updated_at 倒序）。
pub async fn list_members(
    pool: &SqlitePool,
    deck_id: &str,
) -> Result<Vec<DeckMemberRow>, LearnError> {
    deck::list_members_by_deck(pool, deck_id)
        .await
        .map_err(db_err)
}

/// 摘成员（硬删联结；幂等，不存在返 0 行）。
pub async fn remove_member(
    pool: &SqlitePool,
    deck_id: &str,
    user_id: &str,
) -> Result<(), LearnError> {
    deck::unlink_deck_member(pool, deck_id, user_id)
        .await
        .map_err(db_err)?;
    Ok(())
}

/// 入组码查卡组（命中 idx_dm_code 部分索引；返回 deck_id 去重保序）。
pub async fn find_decks_by_share_code(
    pool: &SqlitePool,
    code: &str,
) -> Result<Vec<String>, LearnError> {
    let rows = deck::list_members_by_share_code(pool, code)
        .await
        .map_err(db_err)?;
    let mut seen = HashSet::new();
    Ok(rows
        .into_iter()
        .map(|m| m.deck_id)
        .filter(|d| seen.insert(d.clone()))
        .collect())
}

/// 可见卡组 id（LRN-17/18 本地逻辑先行）：本人 owner 卡组 + status='active' 的
/// 共享成员卡组（invited/removed 不可见）；owner 在前（updated_at 倒序），共享按 id 稳定序。
pub async fn list_visible_deck_ids(
    pool: &SqlitePool,
    user_id: &str,
) -> Result<Vec<String>, LearnError> {
    let owned = deck::list_decks_by_user(pool, user_id)
        .await
        .map_err(db_err)?;
    let mut ids: Vec<String> = owned.into_iter().map(|d| d.id).collect();
    let seen: HashSet<String> = ids.iter().cloned().collect();
    let shared: Vec<(String,)> = sqlx::query_as(
        "SELECT DISTINCT m.deck_id FROM deck_member m JOIN deck d ON d.id = m.deck_id \
         WHERE m.user_id = ? AND m.status = 'active' AND d.deleted = 0 ORDER BY m.deck_id",
    )
    .bind(user_id)
    .fetch_all(pool)
    .await
    .map_err(db_err)?;
    for (deck_id,) in shared {
        if !seen.contains(&deck_id) {
            ids.push(deck_id);
        }
    }
    Ok(ids)
}

/// 可见卡组行（可见 id → 全列回读；本地 tombstone 行不出，与列表口径一致）。
pub async fn list_visible_decks(
    pool: &SqlitePool,
    user_id: &str,
) -> Result<Vec<DeckRow>, LearnError> {
    let ids = list_visible_deck_ids(pool, user_id).await?;
    let mut rows = Vec::with_capacity(ids.len());
    for id in ids {
        if let Some(row) = deck::get_deck(pool, &id).await.map_err(db_err)? {
            if !row.deleted {
                rows.push(row);
            }
        }
    }
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{connect, run_migrations};
    use hermitix_net::UserInfo;
    use sqlx::SqlitePool;

    async fn pool() -> SqlitePool {
        let p = connect("sqlite::memory:").await.expect("pool");
        run_migrations(&p).await.expect("migrations");
        p
    }

    /// mockito server + 已登录客户端（Bearer 由 TokenStore 注入，mock 不校验令牌）。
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

    fn deck_row(id: &str, user_id: &str, name: &str) -> DeckRow {
        DeckRow {
            id: id.into(),
            user_id: user_id.into(),
            name: name.into(),
            description: None,
            visibility: String::from("private"),
            server_rev: 0,
            deleted: false,
            deleted_at: None,
        }
    }

    fn member(id: &str, deck_id: &str, user_id: &str, role: &str, status: &str) -> DeckMemberRow {
        DeckMemberRow {
            id: id.into(),
            deck_id: deck_id.into(),
            user_id: user_id.into(),
            role: role.into(),
            status: status.into(),
            invited_by: None,
            share_code: None,
            server_rev: 0,
        }
    }

    /// Host 信封回包头（code="ok"）。
    fn envelope(data: serde_json::Value) -> String {
        serde_json::json!({"code":"ok","message":"","traceId":"t-decks","data":data}).to_string()
    }

    /// GET decks 刷新 + 本地优先 + cap=200 上限保护（G3）。
    #[tokio::test]
    async fn deck_list_refreshes_local_first_and_caps() {
        let mut server = mockito::Server::new_async().await;
        let m = server
            .mock("GET", "/api/learn/decks")
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(envelope(serde_json::json!([
                {"id":"d9","userId":"u1","name":"服务端卡组","createdAt":"2026-11-01T10:00:00"},
                {"id":"d8","userId":"u2","name":"别人的卡组","createdAt":"2026-11-01T10:00:00"}
            ])))
            .expect(1)
            .create_async()
            .await;
        let client = logged_client(&server).await;
        let p = pool().await;
        // 先落一张服务端没有的本地行（验证 upsert 不清本地、缓存优先）。
        deck::upsert_decks(&p, &[deck_row("d1", "u1", "本地卡组")])
            .await
            .unwrap();
        let rows = list(&client, &p).await.expect("list");
        assert_eq!(rows.len(), 2, "本地 d1 + 服务端 d9（d8 属 u2 防御性过滤）");
        assert!(rows.iter().any(|d| d.id == "d1" && d.name == "本地卡组"));
        let pulled = rows.iter().find(|d| d.id == "d9").expect("d9 应入镜");
        assert_eq!(pulled.name, "服务端卡组");
        assert_eq!(
            pulled.visibility, "private",
            "新行落私有默认（服务端无 visibility）"
        );
        m.assert_async().await;
    }

    /// POST decks 非实体回包 {id,name} → 本地乐观行（D-LEARN-03）。
    #[tokio::test]
    async fn deck_create_optimistic_local_row() {
        let mut server = mockito::Server::new_async().await;
        let m = server
            .mock("POST", "/api/learn/decks")
            .with_status(200)
            .with_header("content-type", "application/json")
            .match_body(mockito::Matcher::PartialJson(
                serde_json::json!({"name":"英语"}),
            ))
            .with_body(envelope(serde_json::json!({"id":"d3","name":"英语"})))
            .expect(1)
            .create_async()
            .await;
        let client = logged_client(&server).await;
        let p = pool().await;
        let row = create(&client, &p, "英语").await.expect("create");
        assert_eq!(row.id, "d3");
        assert_eq!(row.user_id, "u1", "user_id 取 TokenStore 快照");
        let back = deck::get_deck(&p, "d3")
            .await
            .unwrap()
            .expect("乐观行应落库");
        assert_eq!(back, row);
        m.assert_async().await;
    }

    /// PUT decks/{id} 非实体回包 {id,updated:true} → 本地读-改-写。
    #[tokio::test]
    async fn deck_rename_non_entity_ack_local_update() {
        let mut server = mockito::Server::new_async().await;
        let m = server
            .mock("PUT", "/api/learn/decks/d1")
            .with_status(200)
            .with_header("content-type", "application/json")
            .match_body(mockito::Matcher::PartialJson(
                serde_json::json!({"name":"新名字"}),
            ))
            .with_body(envelope(serde_json::json!({"id":"d1","updated":true})))
            .expect(1)
            .create_async()
            .await;
        let client = logged_client(&server).await;
        let p = pool().await;
        deck::upsert_decks(&p, &[deck_row("d1", "u1", "旧名字")])
            .await
            .unwrap();
        let row = rename(&client, &p, "d1", "新名字").await.expect("rename");
        assert_eq!(row.name, "新名字");
        assert_eq!(
            deck::get_deck(&p, "d1").await.unwrap().unwrap().name,
            "新名字"
        );
        m.assert_async().await;
    }

    /// DELETE decks/{id} 204 无体（Ok(None)）→ 本地 tombstone（UI 层 30 天兜底，不做假闭环）。
    #[tokio::test]
    async fn deck_delete_204_tombstones_locally_with_cards() {
        let mut server = mockito::Server::new_async().await;
        let m = server
            .mock("DELETE", "/api/learn/decks/d1")
            .with_status(204)
            .expect(1)
            .create_async()
            .await;
        let client = logged_client(&server).await;
        let p = pool().await;
        deck::upsert_decks(&p, &[deck_row("d1", "u1", "待删卡组")])
            .await
            .unwrap();
        deck::upsert_cards(
            &p,
            &[crate::db::deck::CardRow {
                id: "k1".into(),
                deck_id: "d1".into(),
                user_id: "u1".into(),
                front: "f".into(),
                back: "b".into(),
                tags_json: None,
                lesson_id: None,
                ease: 250,
                interval_days: 0,
                due_at: "2026-11-20T00:00:00.000Z".into(),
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
        delete(&client, &p, "d1").await.expect("delete");
        assert!(deck::get_deck(&p, "d1").await.unwrap().unwrap().deleted);
        assert!(
            deck::list_cards_by_deck(&p, "d1").await.unwrap().is_empty(),
            "卡片本地级联 tombstone"
        );
        // 幂等：重复 tombstone 返 0（服务端已硬删，本地仅 UI 兜底）。
        assert_eq!(deck::tombstone_deck(&p, "d1").await.unwrap(), 0);
        m.assert_async().await;
    }

    /// 离线可读：服务端不可达（mockito 无匹配 → 404）时本地快照照出（重连收敛口径）。
    #[tokio::test]
    async fn deck_list_offline_readable_local_snapshot() {
        let server = mockito::Server::new_async().await;
        let client = logged_client(&server).await;
        let p = pool().await;
        deck::upsert_decks(
            &p,
            &[
                deck_row("d1", "u1", "卡组一"),
                deck_row("d2", "u1", "卡组二"),
            ],
        )
        .await
        .unwrap();
        let rows = list(&client, &p).await.expect("离线仍可读");
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].id, "d1");
        assert_eq!(rows[1].id, "d2");
    }

    /// 空名本地前置拒绝（不发起 HTTP；服务端同校验 400，客户端先行收敛）。
    #[tokio::test]
    async fn deck_create_rejects_empty_name_without_http() {
        let server = mockito::Server::new_async().await;
        let client = logged_client(&server).await;
        let p = pool().await;
        let err = create(&client, &p, "   ").await.expect_err("空名应拒");
        assert!(
            matches!(err, LearnError::Validation(ref m) if m.contains("卡组名不能为空")),
            "{err:?}"
        );
        // 未登录同样本地前置拒绝（不透出网络细节）。
        let anon = LearnClient::connect(server.url().as_str()).await.unwrap();
        let err = create(&anon, &p, "英语").await.expect_err("未登录应拒");
        assert!(
            matches!(err, LearnError::Validation(ref m) if m.contains("未登录")),
            "{err:?}"
        );
    }

    /// G2 本地先行：成员 upsert/列成员/入组码/摘除（deck 无服务端共享端点）。
    #[tokio::test]
    async fn g2_member_lifecycle_and_share_code() {
        let p = pool().await;
        let mut shared = member("m2", "d1", "u2", "editor", "active");
        shared.share_code = Some(String::from("FAM-7K2"));
        upsert_member(&p, &member("m1", "d1", "u1", "owner", "active"))
            .await
            .unwrap();
        upsert_member(&p, &shared).await.unwrap();
        assert_eq!(list_members(&p, "d1").await.unwrap().len(), 2);
        assert_eq!(
            find_decks_by_share_code(&p, "FAM-7K2").await.unwrap(),
            vec![String::from("d1")]
        );
        assert!(find_decks_by_share_code(&p, "GHOST")
            .await
            .unwrap()
            .is_empty());
        // 幂等 upsert（uk_dm 同键返错由 db 层唯一索引保证；同 id upsert 为镜像全列覆写）。
        let mut again = member("m2", "d1", "u2", "viewer", "active");
        again.share_code = Some(String::from("FAM-QQ9"));
        again.server_rev = 3;
        upsert_member(&p, &again).await.unwrap();
        let rows = list_members(&p, "d1").await.unwrap();
        let m2 = rows.iter().find(|m| m.id == "m2").expect("m2 在册");
        assert_eq!(m2.role, "viewer", "同 id upsert 覆写角色");
        assert_eq!(m2.status, "active");
        assert_eq!(
            m2.share_code.as_deref(),
            Some("FAM-QQ9"),
            "同 id upsert 全列覆写入组码"
        );
        assert_eq!(m2.server_rev, 3, "同 id upsert 覆写 server_rev");
        remove_member(&p, "d1", "u2").await.unwrap();
        assert_eq!(list_members(&p, "d1").await.unwrap().len(), 1);
        assert!(find_decks_by_share_code(&p, "FAM-QQ9")
            .await
            .unwrap()
            .is_empty());
        assert!(find_decks_by_share_code(&p, "FAM-7K2")
            .await
            .unwrap()
            .is_empty());
        // 幂等摘除。
        remove_member(&p, "d1", "u2").await.unwrap();
    }

    /// G2 可见性过滤：owner + active 成员可见；invited/removed 不可见；tombstone 不出。
    #[tokio::test]
    async fn g2_visible_decks_owner_and_active_member() {
        let p = pool().await;
        deck::upsert_decks(
            &p,
            &[
                deck_row("d1", "u1", "我的卡组"),
                deck_row("d2", "u2", "共享卡组"),
                deck_row("d3", "u2", "待接受卡组"),
                deck_row("d4", "u2", "已删共享卡组"),
            ],
        )
        .await
        .unwrap();
        // d2：active 成员；d3：invited（不可见）；d4：active 但本地 tombstone。
        upsert_member(&p, &member("m2", "d2", "u1", "editor", "active"))
            .await
            .unwrap();
        upsert_member(&p, &member("m3", "d3", "u1", "viewer", "invited"))
            .await
            .unwrap();
        upsert_member(&p, &member("m4", "d4", "u1", "viewer", "active"))
            .await
            .unwrap();
        deck::tombstone_deck(&p, "d4").await.unwrap();
        let ids = list_visible_deck_ids(&p, "u1").await.unwrap();
        assert_eq!(ids, vec![String::from("d1"), String::from("d2")]);
        let rows = list_visible_decks(&p, "u1").await.unwrap();
        assert_eq!(rows.len(), 2, "tombstone d4 不出；invited d3 不可见");
        assert_eq!(rows[0].id, "d1", "owner 在前（updated_at 倒序）");
        assert_eq!(rows[1].id, "d2");
    }

    /// cap=200 上限保护（纯函数截断；G3/T-LEARN-02）。
    #[test]
    fn cap_decks_truncates_at_200() {
        let rows: Vec<DeckRow> = (0..250)
            .map(|i| deck_row(&format!("d{i}"), "u1", "卡组"))
            .collect();
        let capped = cap_decks(rows);
        assert_eq!(capped.len(), LIST_CAP);
        assert_eq!(capped[0].id, "d0");
        assert_eq!(capped[LIST_CAP - 1].id, "d199");
        assert_eq!(cap_decks(Vec::new()).len(), 0);
    }
}

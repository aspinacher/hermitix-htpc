// learn cards api (rule-22 split)
#[allow(unused_imports)]
use super::common::*;
#[allow(unused_imports)]
use super::types::*;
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
use sqlx::SqlitePool;

/// 服务端刷新（GET decks/{id}/cards 全量 → 逐 DTO 读既有行保本地列 → 整批 upsert）。
/// 只收本用户、本卡组的行（服务端 G16 修复后双过滤；防御性再过滤）。
/// 返回 upsert 行数；网络错误上抛（调用方 list 决定离线兜底）。
pub async fn refresh(
    client: &LearnClient,
    pool: &SqlitePool,
    deck_id: &str,
    user_id: &str,
) -> Result<usize, LearnError> {
    let dtos: Vec<CardDto> = client
        .get(
            &format!("/api/learn/decks/{deck_id}/cards"),
            Queue::Interactive,
        )
        .await?;
    let mut rows: Vec<CardRow> = Vec::with_capacity(dtos.len());
    for dto in &dtos {
        if dto.user_id != user_id || dto.deck_id != deck_id {
            continue;
        }
        let existing = deck::get_card(pool, &dto.id).await.map_err(db_err)?;
        rows.push(card_from_dto(dto, existing.as_ref()));
    }
    if rows.is_empty() {
        return Ok(0);
    }
    let n = deck::upsert_cards(pool, &rows).await.map_err(db_err)?;
    Ok(n as usize)
}

/// LRN-12 卡片列表（缓存优先读：先本地后服务端刷新；刷新失败=离线可读）。
/// cap=200 上限保护（G3；db 层已按 created_at 升序稳定排序）。
/// 读口属主隔离（D-BOO-01 同族 RT-7）：本地回读镜像服务端双过滤（deck+card 属主），
/// 跨属主/换账号 stale 残留一律空结果（服务端 404 语义，不泄存在性）。
pub async fn list(
    client: &LearnClient,
    pool: &SqlitePool,
    deck_id: &str,
) -> Result<Vec<CardRow>, LearnError> {
    let user_id = current_user_id(client).await?;
    if let Err(e) = refresh(client, pool, deck_id, &user_id).await {
        eprintln!("[learn-cards] refresh skipped: {e}");
    }
    let rows = deck::list_cards_by_deck(pool, &user_id, deck_id)
        .await
        .map_err(db_err)?;
    Ok(rows.into_iter().take(LIST_CAP).collect())
}

/// LRN-12 建卡（本地前置校验 → POST decks/{id}/cards → 服务端回 Card 实体 →
/// 本地镜像落库；SM-2 初值 250/0/due_at=now 随实体回包，UI 零构造）。
pub async fn create(
    client: &LearnClient,
    pool: &SqlitePool,
    deck_id: &str,
    front: &str,
    back: &str,
) -> Result<CardRow, LearnError> {
    let (front, back) = validate_card_text(front, back)?;
    let user_id = current_user_id(client).await?;
    let created: CardDto = client
        .post_json(
            &format!("/api/learn/decks/{deck_id}/cards"),
            &CardTextBody {
                front: front.clone(),
                back: back.clone(),
            },
            Queue::Interactive,
        )
        .await?;
    if created.user_id != user_id {
        return Err(LearnError::Validation(String::from(
            "服务端回包卡片属主与当前用户不一致，拒绝落库",
        )));
    }
    let existing = deck::get_card(pool, &created.id).await.map_err(db_err)?;
    let row = card_from_dto(&created, existing.as_ref());
    deck::upsert_cards(pool, std::slice::from_ref(&row))
        .await
        .map_err(db_err)?;
    Ok(row)
}

/// LRN-12 编辑（本地前置校验 → PUT cards/{id} → {id,updated:true} 非实体回包 →
/// 本地读-改-写；updated=false 视为冲突；本地无行返 NotFound（缺 deck_id 无法补建，
/// 不臆造——请调用方先刷新列表）。
/// 仅覆写 front/back 正文列；SM-2 调度列/本地列不动（评级即时生效口径不因编辑回退）。
pub async fn update(
    client: &LearnClient,
    pool: &SqlitePool,
    card_id: &str,
    front: &str,
    back: &str,
) -> Result<CardRow, LearnError> {
    let (front, back) = validate_card_text(front, back)?;
    let _user_id = current_user_id(client).await?;
    let ack: CardUpdatedDto = client
        .put_json(
            &format!("/api/learn/cards/{card_id}"),
            &CardTextBody {
                front: front.clone(),
                back: back.clone(),
            },
            Queue::Interactive,
        )
        .await?;
    if !ack.updated {
        return Err(LearnError::Conflict(String::from(
            "服务端未确认编辑，请刷新重试",
        )));
    }
    let mut row = deck::get_card(pool, &ack.id)
        .await
        .map_err(db_err)?
        .ok_or_else(|| LearnError::NotFound(String::from("卡片本地不存在，请先刷新卡片列表")))?;
    row.front = front;
    row.back = back;
    deck::upsert_cards(pool, std::slice::from_ref(&row))
        .await
        .map_err(db_err)?;
    Ok(row)
}

/// LRN-12 删卡（DELETE 204 无体，D-LEARN-03 服务端硬删无回收站 →
/// 本地 tombstone 仅 UI 层 30 天兜底；card_deck_link 联结随 tombstone 不再引用，
/// 重拉镜像自然收敛，不硬清 LMS 侧联结行）。
///
/// 204 无体回收同 decks：收敛于 client `delete_req` 唯一收口（net Host 204 空体 →
/// `Internal("（HTTP 204）")` → DELETE 幂等口径回收 `Ok(None)`，同 music/book/vision，
/// 业务层零重复）；本版服务端硬删 = 204 无体是唯一成功回包。
pub async fn delete(
    client: &LearnClient,
    pool: &SqlitePool,
    card_id: &str,
) -> Result<(), LearnError> {
    let _user_id = current_user_id(client).await?;
    let resp: Option<serde_json::Value> = client
        .delete_req(&format!("/api/learn/cards/{card_id}"), Queue::Interactive)
        .await?;
    if resp.is_some() {
        return Err(LearnError::Conflict(String::from("删除回包非预期，请刷新")));
    }
    deck::tombstone_card(pool, card_id).await.map_err(db_err)?;
    Ok(())
}

/// 本地读卡（镜像库；供会话/详情复用）。**属主隔离口径**（RT-11 补残，
/// D-BOO-01 同族）：card 属主 + deck 属主双过滤——他人卡/换账号 stale 残留
/// 一律 None（服务端 `GET cards/{id}` 404 语义，不泄存在性；T-LEARN-06 缓存
/// 镜像不得放大可见集）。
pub async fn get(
    pool: &SqlitePool,
    user_id: &str,
    card_id: &str,
) -> Result<Option<CardRow>, LearnError> {
    deck::get_card_visible(pool, user_id, card_id)
        .await
        .map_err(db_err)
}

// ====== G7 扩展点（错题转卡片，Could/M6）=====
// 口径：客户端本地生成复用本模块 POST cards 的能力（vision/media 错题 →
// 拼装 front/back 文本 → create）。本期不做入口/触发；扩展时仅需在上层错题域
// 调用 `cards::create`，本模块零改。tags_json 现无服务端入口（G1 v1 纯文本）。

// ====== 批量导入（本地文本解析；无服务端批量端点，逐条走 POST cards）=====

//! cards（M5-c，LRN-12）：卡片管理业务层（双面编辑/批量导入/搜索/长度前端拦截）。
//!
//! 契约锚（docs/需求文档/领域细分/学习领域/契约盘点.md）：
//! - GET/POST /api/learn/decks/{id}/cards（列表/新增）；PUT/DELETE /api/learn/cards/{id}（编辑/删除）。
//! - **D-LEARN-03 非实体包双形态**同 decks；DELETE 204 无体。
//! - **front ≤1000 / back ≤2000 前端拦截**（盘点 §5.2 实证口径：超限本地拒绝并提示，
//!   不等服务端报错）→ 本模块 validate 前置，LearnError::Validation。
//! - G1 终裁 v1：front/back 纯文本；媒体卡片/公式渲染列 Won't（LRN-23 预留位不回填），
//!   本期不做任何媒体字段。
//! - G3 无分页：卡片列表 cap=200 客户端上限保护（同 decks）。
//! - G7 错题转卡片（Could/M6）：客户端本地生成复用 POST cards 的能力本期预留扩展点，
//!   不做入口；批量导入=本地文本解析（UTF-8，front/back 制表符分隔，失败行按行号定位）。
//!
//! 镜像落地：db::deck 卡片族（upsert_cards/list_cards_by_deck/get_card/tombstone_card/
//! upsert_card_deck_links）。tags_json 禁作过滤键（P4）——写入前 JSON 边界校验已在 db 层，
//! 本模块搜索仅 front/back 本地模糊（镜像库内，2000 卡 ≤1s 口径由索引+预排序承接）。
//! 验收（LRN-12）：front/back 超限拦截；批量导入 500 张失败行定位；搜索阈值达标。
use hermitix_net::Queue;
use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;

use crate::client::{LearnClient, LearnError};
use crate::db::deck::{self, CardRow};
use crate::decks::{current_user_id, db_err};

/// G3/T-LEARN-02 卡片列表上限保护（同 decks：服务端 ORDER BY created_at 全量无分页）。
pub const LIST_CAP: usize = 200;

/// front 长度上限（盘点 §5.2 前端拦截口径：超限本地拒绝，不等服务端报错）。
pub const FRONT_MAX: usize = 1000;

/// back 长度上限（同上）。
pub const BACK_MAX: usize = 2000;

/// card 全列 SELECT 投影（search 复用；created_at/updated_at 由 DB 自管不入行）。
const CARD_COLUMNS: &str = "id, deck_id, user_id, front, back, tags_json, lesson_id, ease, \
     interval_days, due_at, lapses, last_grade, last_reviewed_at, share_code, server_rev, \
     deleted, deleted_at";

/// 正文本校验（盘点 §3：服务端 POST cards 入参 {front,back} 非空 400；
/// §5.2 front ≤1000 / back ≤2000 **前端拦截**——本地前置拒绝省一次必败往返，
/// chars 计数防多字节截断误判）。返回去首尾空白后的正文。
pub fn validate_card_text(front: &str, back: &str) -> Result<(String, String), LearnError> {
    let front = front.trim();
    if front.is_empty() {
        return Err(LearnError::Validation(String::from("卡面不能为空")));
    }
    if front.chars().count() > FRONT_MAX {
        return Err(LearnError::Validation(format!("卡面不超过 {FRONT_MAX} 字")));
    }
    let back = back.trim();
    if back.is_empty() {
        return Err(LearnError::Validation(String::from("卡背不能为空")));
    }
    if back.chars().count() > BACK_MAX {
        return Err(LearnError::Validation(format!("卡背不超过 {BACK_MAX} 字")));
    }
    Ok((front.to_string(), back.to_string()))
}

/// Card DTO（盘点 §3：`Card{id,deckId,userId,front,back,ease,intervalDays,dueAt,createdAt}`
/// camelCase 平铺；POST 回 Card 实体=初值 ease=250/interval_days=0/due_at=now）。
/// tags/lesson_id 服务端无入口（G1 v1 纯文本，LRN-23 预留位不回填）。
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CardDto {
    pub id: String,
    pub deck_id: String,
    pub user_id: String,
    pub front: String,
    pub back: String,
    /// SM-2 初始 250（2.50×100；服务端建卡初值，容缺失默认同值）。
    #[serde(default = "default_ease")]
    pub ease: i64,
    #[serde(default)]
    pub interval_days: i64,
    pub due_at: String,
    #[serde(default)]
    pub created_at: Option<String>,
}

/// ease 默认 250（服务端建卡初值 1:1）。
fn default_ease() -> i64 {
    250
}

/// PUT cards/{id} 非实体回包（D-LEARN-03：`{id,updated:true}`，无 LWW 仲裁字段）。
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct CardUpdatedDto {
    pub id: String,
    pub updated: bool,
}

/// POST/PUT cards 请求体（{front,back}；json! 同族序列化，禁拼串）。
#[derive(Debug, Serialize)]
pub struct CardTextBody {
    pub front: String,
    pub back: String,
}

/// CardDto → 镜像行（本地不回滚语义，同 decks `deck_from_dto`）：
/// 服务端八列（id/deck_id/user_id/front/back/ease/interval_days/due_at）整体覆写；
/// 本地列（tags_json/lesson_id/lapses/last_grade/last_reviewed_at/share_code）服务端
/// 不承载 → 保留既有本地值，新行落零值默认（ease 由服务端给定）。
pub fn card_from_dto(dto: &CardDto, existing: Option<&CardRow>) -> CardRow {
    let mut row = existing.cloned().unwrap_or_else(|| CardRow {
        id: dto.id.clone(),
        deck_id: dto.deck_id.clone(),
        user_id: dto.user_id.clone(),
        front: dto.front.clone(),
        back: dto.back.clone(),
        tags_json: None,
        lesson_id: None,
        ease: dto.ease,
        interval_days: dto.interval_days,
        due_at: dto.due_at.clone(),
        lapses: 0,
        last_grade: None,
        last_reviewed_at: None,
        share_code: None,
        server_rev: 0,
        deleted: false,
        deleted_at: None,
    });
    row.id = dto.id.clone();
    row.deck_id = dto.deck_id.clone();
    row.user_id = dto.user_id.clone();
    row.front = dto.front.clone();
    row.back = dto.back.clone();
    row.ease = dto.ease;
    row.interval_days = dto.interval_days;
    row.due_at = dto.due_at.clone();
    row
}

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

/// 导入解析行（成功行：行号 + 去空白正文）。
#[derive(Debug, Clone, PartialEq)]
pub struct ImportRow {
    pub line: usize,
    pub front: String,
    pub back: String,
}

/// 导入解析失败行（按行号定位：验收「导入 500 张失败行定位」）。
#[derive(Debug, Clone, PartialEq)]
pub struct ImportError {
    pub line: usize,
    pub reason: String,
}

/// 导入文本解析（纯函数：UTF-8，front⇥back 制表符分隔；空行跳过；
/// 失败行按 1 起始行号定位，含超限/空值——单行失败不影响其余行解析）。
pub fn parse_import(text: &str) -> (Vec<ImportRow>, Vec<ImportError>) {
    let mut rows = Vec::new();
    let mut errors = Vec::new();
    for (idx, raw) in text.lines().enumerate() {
        let line_no = idx + 1;
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Some((front, back)) = trimmed.split_once('\t') else {
            errors.push(ImportError {
                line: line_no,
                reason: String::from("缺少制表符分隔（格式：front ⇥ back）"),
            });
            continue;
        };
        match validate_card_text(front, back) {
            Ok((front, back)) => rows.push(ImportRow {
                line: line_no,
                front,
                back,
            }),
            Err(e) => errors.push(ImportError {
                line: line_no,
                reason: e.to_string(),
            }),
        }
    }
    (rows, errors)
}

/// 批量导入（逐条 POST cards：服务端无批量端点。返回成功张数 + 解析失败行清单。
/// 网络/落库失败为致命错（Err 上抛，不做部分成功假闭环）。
pub async fn import_cards(
    client: &LearnClient,
    pool: &SqlitePool,
    deck_id: &str,
    text: &str,
) -> Result<(usize, Vec<ImportError>), LearnError> {
    let (rows, errors) = parse_import(text);
    let mut created = 0usize;
    for row in &rows {
        create(client, pool, deck_id, &row.front, &row.back).await?;
        created += 1;
    }
    Ok((created, errors))
}

/// LIKE 通配符转义（`%`/`_`/`\` 按字面匹配；search 前置，SQL 侧 ESCAPE '\'）。
pub fn escape_like(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' | '%' | '_' => {
                out.push('\\');
                out.push(c);
            }
            _ => out.push(c),
        }
    }
    out
}

/// 本地搜索（镜像库 front/back 模糊；tags_json 禁作过滤键 P4——不搜 payload）。
/// cap=200；排除 tombstone；updated_at 倒序稳定快照。
pub async fn search(
    pool: &SqlitePool,
    user_id: &str,
    keyword: &str,
) -> Result<Vec<CardRow>, LearnError> {
    if keyword.trim().is_empty() {
        return Ok(Vec::new());
    }
    let pattern = format!("%{}%", escape_like(keyword.trim()));
    let sql = format!(
        "SELECT {CARD_COLUMNS} FROM card \
         WHERE user_id = ? AND deleted = 0 \
         AND (front LIKE ? ESCAPE '\\' OR back LIKE ? ESCAPE '\\') \
         ORDER BY updated_at DESC, id LIMIT ?"
    );
    let rows: Vec<CardRow> = sqlx::query_as(&sql)
        .bind(user_id)
        .bind(&pattern)
        .bind(&pattern)
        .bind(LIST_CAP as i64)
        .fetch_all(pool)
        .await
        .map_err(db_err)?;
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

    fn card_dto(
        id: &str,
        deck_id: &str,
        user_id: &str,
        front: &str,
        back: &str,
    ) -> serde_json::Value {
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
}

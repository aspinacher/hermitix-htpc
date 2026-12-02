//! 记忆卡族四表仓储（03 卷 §4.6，迁移 0010）：deck / card / deck_member / card_deck_link。
//! v1 唯一可写面（T-LEARN-05：LMS 13 表只拉不写，本族 + review 链可写、进 outbox）。
//! SM-2 权威位口径（v1.1 终签）：card 的 ease/interval_days/due_at/lapses/last_grade/last_reviewed_at
//! 为**本地计算写入列**（评级即时生效、UI 零等待；重连后服务端 recompute 终态覆盖本地镜像收敛校准）；
//! ease 整型百分值×100（250=2.50，禁 REAL 舍入漂移）；SM-2 状态派生不落库。
//! deck/card 服务端 DELETE 为硬删无回收站（D-LEARN-03）→ 本地 tombstone 仅 UI 层 30 天兜底，不做可恢复假闭环。
//! D-LEARN-01/02 兜底：list_due/list_due_in_deck 按 idx_card_due 本地全量 due 排序 + 按卡组本地过滤
//! （服务端 limit 50 硬编码、无 deck_id 维度，与服务端分批重拉互补）。
//! tags_json=payload 禁作过滤键（P4），写入前过 JSON 边界校验。
//! 全部函数泛型 Executor：调用方可传 &pool 或 &mut tx，兑现 P1 同库同事务红线。

/// payload JSON 边界校验（card.tags_json）：非法 JSON 直接拒绝，避免缓存落下读取侧垃圾行。
fn validate_tags_json(tags: Option<&str>) -> Result<(), sqlx::Error> {
    match tags {
        Some(s) => serde_json::from_str::<serde_json::Value>(s)
            .map(|_| ())
            .map_err(|e| sqlx::Error::Protocol(format!("card tags_json 非合法 JSON: {e}"))),
        None => Ok(()),
    }
}

/// 复习队列简报（列表投影：id/deck_id/front/due_at + 调度态 SM-2 列）。
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct CardBrief {
    pub id: String,
    pub deck_id: String,
    pub front: String,
    pub due_at: String,
    pub ease: i64,
    pub interval_days: i64,
    pub lapses: i64,
}

// ====== deck（LRN-E13；owner 单写，共享成员走 deck_member） ======

/// deck 镜像行（created_at/updated_at 由 DB 自管，不入投影）。
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct DeckRow {
    pub id: String,
    /// owner（G16 修复后属主校验全量；共享成员走 deck_member）。
    pub user_id: String,
    pub name: String,
    /// V2 ADD COLUMN。
    pub description: Option<String>,
    pub visibility: String,
    pub server_rev: i64,
    pub deleted: bool,
    pub deleted_at: Option<String>,
}

const DECK_HEAD: &str = "INSERT INTO deck(id, user_id, name, description, visibility, \
     server_rev, deleted, deleted_at, updated_at) VALUES";

/// 单行 8 个业务列占位（updated_at 走 strftime TXT_NOW）；按行数重复生成，绝不拼值。
const DECK_ROW: &str = "(?,?,?,?,?,?,?,?, strftime('%Y-%m-%dT%H:%M:%fZ','now'))";

const DECK_TAIL: &str = " \
     ON CONFLICT(id) DO UPDATE SET \
     user_id = excluded.user_id, name = excluded.name, \
     description = excluded.description, visibility = excluded.visibility, \
     server_rev = excluded.server_rev, deleted = excluded.deleted, \
     deleted_at = excluded.deleted_at, updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now')";

/// 整批镜像 upsert（服务端刷新语义，created_at 不动，二次执行幂等）。
pub async fn upsert_decks<'e, E>(executor: E, rows: &[DeckRow]) -> Result<u64, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    if rows.is_empty() {
        return Ok(0);
    }
    let mut sql = String::from(DECK_HEAD);
    sql.push(' ');
    sql.push_str(DECK_ROW);
    for _ in 1..rows.len() {
        sql.push(',');
        sql.push_str(DECK_ROW);
    }
    sql.push_str(DECK_TAIL);
    let mut q = sqlx::query(&sql);
    for r in rows {
        q = q
            .bind(&r.id)
            .bind(&r.user_id)
            .bind(&r.name)
            .bind(r.description.as_deref())
            .bind(&r.visibility)
            .bind(r.server_rev)
            .bind(r.deleted)
            .bind(r.deleted_at.as_deref());
    }
    let res = q.execute(executor).await?;
    Ok(res.rows_affected())
}

/// 全列回读（单 id；不存在返 None）。
pub async fn get_deck<'e, E>(executor: E, id: &str) -> Result<Option<DeckRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    const SQL: &str = "SELECT id, user_id, name, description, visibility, server_rev, \
         deleted, deleted_at FROM deck WHERE id = ?";
    let row: Option<DeckRow> = sqlx::query_as(SQL)
        .bind(id)
        .fetch_optional(executor)
        .await?;
    Ok(row)
}

/// 我的卡组（命中 idx_deck_user；排 deleted；updated_at 倒序=服务端全量无分页兜底）。
pub async fn list_decks_by_user<'e, E>(
    executor: E,
    user_id: &str,
) -> Result<Vec<DeckRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    const SQL: &str = "SELECT id, user_id, name, description, visibility, server_rev, \
         deleted, deleted_at FROM deck \
         WHERE user_id = ? AND deleted = 0 ORDER BY updated_at DESC";
    let rows: Vec<DeckRow> = sqlx::query_as(SQL)
        .bind(user_id)
        .fetch_all(executor)
        .await?;
    Ok(rows)
}

/// 本地 tombstone（仅命中存活行；幂等，重复删返 0；仅 UI 层兜底，D-LEARN-03）。
pub async fn tombstone_deck<'e, E>(executor: E, id: &str) -> Result<u64, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let res = sqlx::query(
        "UPDATE deck SET deleted = 1, deleted_at = strftime('%Y-%m-%dT%H:%M:%fZ','now'), \
         updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id = ? AND deleted = 0",
    )
    .bind(id)
    .execute(executor)
    .await?;
    Ok(res.rows_affected())
}

// ====== card（LRN-E14；本地 SM-2 写列 + 服务端终态校准） ======

/// card 镜像行（created_at/updated_at 由 DB 自管，不入投影）。
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct CardRow {
    pub id: String,
    pub deck_id: String,
    pub user_id: String,
    /// v1 纯文本（LEARN-G01；markdown 子集仅显示）。
    pub front: String,
    pub back: String,
    /// V2 ADD COLUMN；payload 禁作过滤键（P4）。
    pub tags_json: Option<String>,
    /// 卡片挂课时（LRN-E21 关系归一到 card_deck_link，本列为冗余快照）。
    pub lesson_id: Option<String>,
    /// SM-2 ease：整型百分值×100（250=2.50；DB CHECK 130..350 兜底）。
    pub ease: i64,
    pub interval_days: i64,
    /// 本地 SM-2 计算结果（离线缓存排期）；服务端终态权威=重连后覆盖校准。
    pub due_at: String,
    pub lapses: i64,
    /// 四档评级（Sm2.java:24-49 1:1 复刻；DB CHECK 0..3）。
    pub last_grade: Option<i64>,
    pub last_reviewed_at: Option<String>,
    /// V2 ADD COLUMN（家庭共享入组码）。
    pub share_code: Option<String>,
    pub server_rev: i64,
    pub deleted: bool,
    pub deleted_at: Option<String>,
}

const CARD_HEAD: &str = "INSERT INTO card(id, deck_id, user_id, front, back, tags_json, \
     lesson_id, ease, interval_days, due_at, lapses, last_grade, last_reviewed_at, \
     share_code, server_rev, deleted, deleted_at, updated_at) VALUES";

/// 单行 17 个业务列占位（updated_at 走 strftime TXT_NOW）；按行数重复生成，绝不拼值。
const CARD_ROW: &str = "(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?, strftime('%Y-%m-%dT%H:%M:%fZ','now'))";

const CARD_TAIL: &str = " \
     ON CONFLICT(id) DO UPDATE SET \
     deck_id = excluded.deck_id, user_id = excluded.user_id, front = excluded.front, \
     back = excluded.back, tags_json = excluded.tags_json, lesson_id = excluded.lesson_id, \
     ease = excluded.ease, interval_days = excluded.interval_days, \
     due_at = excluded.due_at, lapses = excluded.lapses, \
     last_grade = excluded.last_grade, last_reviewed_at = excluded.last_reviewed_at, \
     share_code = excluded.share_code, server_rev = excluded.server_rev, \
     deleted = excluded.deleted, deleted_at = excluded.deleted_at, \
     updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now')";

/// 整批镜像 upsert（服务端刷新语义，created_at 不动，二次执行幂等）。
/// tags_json 过 JSON 边界校验：非法负载整批拒绝、行不落库。
/// SM-2 调度列由调用方本地计算后随行写入（评级即时生效；读原行→改字段→回写流程见 get_card）。
pub async fn upsert_cards<'e, E>(executor: E, rows: &[CardRow]) -> Result<u64, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    for r in rows {
        validate_tags_json(r.tags_json.as_deref())?;
    }
    if rows.is_empty() {
        return Ok(0);
    }
    let mut sql = String::from(CARD_HEAD);
    sql.push(' ');
    sql.push_str(CARD_ROW);
    for _ in 1..rows.len() {
        sql.push(',');
        sql.push_str(CARD_ROW);
    }
    sql.push_str(CARD_TAIL);
    let mut q = sqlx::query(&sql);
    for r in rows {
        q = q
            .bind(&r.id)
            .bind(&r.deck_id)
            .bind(&r.user_id)
            .bind(&r.front)
            .bind(&r.back)
            .bind(r.tags_json.as_deref())
            .bind(r.lesson_id.as_deref())
            .bind(r.ease)
            .bind(r.interval_days)
            .bind(&r.due_at)
            .bind(r.lapses)
            .bind(r.last_grade)
            .bind(r.last_reviewed_at.as_deref())
            .bind(r.share_code.as_deref())
            .bind(r.server_rev)
            .bind(r.deleted)
            .bind(r.deleted_at.as_deref());
    }
    let res = q.execute(executor).await?;
    Ok(res.rows_affected())
}

/// 全列回读（单 id；SM-2 读-改-写流程的取行口；不存在返 None）。
/// **写路径原语**（镜像 upsert 既有行保列、review flip 取全文）：行源自信会话
/// 服务端响应/已按属主过滤的队列，本函数不过滤属主；**用户可见读口一律走
/// `get_card_visible`**（RT-11 补残，D-BOO-01 同族）。
pub async fn get_card<'e, E>(executor: E, id: &str) -> Result<Option<CardRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    const SQL: &str = "SELECT id, deck_id, user_id, front, back, tags_json, lesson_id, ease, \
         interval_days, due_at, lapses, last_grade, last_reviewed_at, share_code, server_rev, \
         deleted, deleted_at FROM card WHERE id = ?";
    let row: Option<CardRow> = sqlx::query_as(SQL)
        .bind(id)
        .fetch_optional(executor)
        .await?;
    Ok(row)
}

/// 按 id **可见**读（RT-11 补残：读口属主隔离 D-BOO-01 同族，镜像
/// `list_cards_by_deck` 双过滤口径）：镜像服务端 `GET cards/{id}`
/// （requireCard + requireOwner——他人卡 404 不泄存在性）——`card.user_id`
/// 与 JOIN 的 `deck.user_id` 双等于当前用户，任一不中即 None；排 deleted 行。
/// 缓存读口不得放大服务端可见集（T-LEARN-06：learn.db 为缓存镜像非权威）。
/// 只改查询、不改表。
pub async fn get_card_visible<'e, E>(
    executor: E,
    user_id: &str,
    id: &str,
) -> Result<Option<CardRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    const SQL: &str = "SELECT c.id, c.deck_id, c.user_id, c.front, c.back, c.tags_json, \
         c.lesson_id, c.ease, c.interval_days, c.due_at, c.lapses, c.last_grade, \
         c.last_reviewed_at, c.share_code, c.server_rev, c.deleted, c.deleted_at \
         FROM card c JOIN deck d ON d.id = c.deck_id \
         WHERE c.id = ? AND c.user_id = ? AND c.deleted = 0 \
         AND d.user_id = ? AND d.deleted = 0";
    let row: Option<CardRow> = sqlx::query_as(SQL)
        .bind(id)
        .bind(user_id)
        .bind(user_id)
        .fetch_optional(executor)
        .await?;
    Ok(row)
}

/// 卡组内卡片（命中 idx_card_deck；排 deleted；ORDER BY created_at=服务端口径，id 兜底保序）。
/// 属主隔离口径（D-BOO-01 同族客户端残口 RT-7）：镜像服务端 `requireDeck`（deck 属主）
/// 与 `listByDeck(deckId, userId)`（card 属主）双过滤——`card.user_id` 与 JOIN 的
/// `deck.user_id` 双等于当前用户；跨属主/换账号 stale 缓存残留行一律空结果
/// （= 服务端 404 语义，不泄存在性）。
///
/// 缓存读口不得放大服务端可见集（T-LEARN-06：learn.db 为缓存镜像非权威）。
/// 只改查询、不改表。
pub async fn list_cards_by_deck<'e, E>(
    executor: E,
    user_id: &str,
    deck_id: &str,
) -> Result<Vec<CardRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    const SQL: &str = "SELECT c.id, c.deck_id, c.user_id, c.front, c.back, c.tags_json, \
         c.lesson_id, c.ease, c.interval_days, c.due_at, c.lapses, c.last_grade, \
         c.last_reviewed_at, c.share_code, c.server_rev, c.deleted, c.deleted_at \
         FROM card c JOIN deck d ON d.id = c.deck_id \
         WHERE c.deck_id = ? AND c.user_id = ? AND c.deleted = 0 \
         AND d.user_id = ? AND d.deleted = 0 \
         ORDER BY c.created_at, c.id";
    let rows: Vec<CardRow> = sqlx::query_as(SQL)
        .bind(deck_id)
        .bind(user_id)
        .bind(user_id)
        .fetch_all(executor)
        .await?;
    Ok(rows)
}

/// 复习队列（命中 idx_card_due 本地全量 due 排序：D-LEARN-01 服务端 limit 50 硬编码兜底；
/// due_at<=now 的到期卡升序；排 deleted；limit 截断=单会话上限本地化）。
pub async fn list_due<'e, E>(
    executor: E,
    user_id: &str,
    limit: i64,
) -> Result<Vec<CardBrief>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    const SQL: &str = "SELECT id, deck_id, front, due_at, ease, interval_days, lapses FROM card \
         WHERE user_id = ? AND deleted = 0 \
         AND due_at <= strftime('%Y-%m-%dT%H:%M:%fZ','now') \
         ORDER BY due_at LIMIT ?";
    let rows: Vec<CardBrief> = sqlx::query_as(SQL)
        .bind(user_id)
        .bind(limit)
        .fetch_all(executor)
        .await?;
    Ok(rows)
}

/// 卡组复习队列（D-LEARN-02 按卡组本地过滤兜底：服务端 dueQueue 无 deck_id 维度）。
pub async fn list_due_in_deck<'e, E>(
    executor: E,
    user_id: &str,
    deck_id: &str,
    limit: i64,
) -> Result<Vec<CardBrief>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    const SQL: &str = "SELECT id, deck_id, front, due_at, ease, interval_days, lapses FROM card \
         WHERE user_id = ? AND deck_id = ? AND deleted = 0 \
         AND due_at <= strftime('%Y-%m-%dT%H:%M:%fZ','now') \
         ORDER BY due_at LIMIT ?";
    let rows: Vec<CardBrief> = sqlx::query_as(SQL)
        .bind(user_id)
        .bind(deck_id)
        .bind(limit)
        .fetch_all(executor)
        .await?;
    Ok(rows)
}

/// 本地 tombstone（仅命中存活行；幂等，重复删返 0；仅 UI 层兜底，D-LEARN-03）。
pub async fn tombstone_card<'e, E>(executor: E, id: &str) -> Result<u64, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let res = sqlx::query(
        "UPDATE card SET deleted = 1, deleted_at = strftime('%Y-%m-%dT%H:%M:%fZ','now'), \
         updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id = ? AND deleted = 0",
    )
    .bind(id)
    .execute(executor)
    .await?;
    Ok(res.rows_affected())
}

// ====== deck_member（LRN-E16；家庭共享卡组权限载体；uk_dm 幂等锚） ======

/// deck_member 镜像行（created_at/updated_at 由 DB 自管，不入投影）。
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct DeckMemberRow {
    pub id: String,
    pub deck_id: String,
    pub user_id: String,
    /// owner|editor|viewer（DB CHECK 闭集；恰好 1 owner 由服务端不变式保证）。
    pub role: String,
    /// invited|active|removed（DB DEFAULT 'invited'）。
    pub status: String,
    pub invited_by: Option<String>,
    pub share_code: Option<String>,
    pub server_rev: i64,
}

const DM_HEAD: &str = "INSERT INTO deck_member(id, deck_id, user_id, role, status, \
     invited_by, share_code, server_rev, updated_at) VALUES";

/// 单行 8 个业务列占位（updated_at 走 strftime TXT_NOW）；按行数重复生成，绝不拼值。
const DM_ROW: &str = "(?,?,?,?,?,?,?,?, strftime('%Y-%m-%dT%H:%M:%fZ','now'))";

const DM_TAIL: &str = " \
     ON CONFLICT(id) DO UPDATE SET \
     deck_id = excluded.deck_id, user_id = excluded.user_id, role = excluded.role, \
     status = excluded.status, invited_by = excluded.invited_by, \
     share_code = excluded.share_code, server_rev = excluded.server_rev, \
     updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now')";

/// 整批镜像 upsert（服务端刷新语义，created_at 不动，二次执行幂等）。
pub async fn upsert_deck_members<'e, E>(
    executor: E,
    rows: &[DeckMemberRow],
) -> Result<u64, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    if rows.is_empty() {
        return Ok(0);
    }
    let mut sql = String::from(DM_HEAD);
    sql.push(' ');
    sql.push_str(DM_ROW);
    for _ in 1..rows.len() {
        sql.push(',');
        sql.push_str(DM_ROW);
    }
    sql.push_str(DM_TAIL);
    let mut q = sqlx::query(&sql);
    for r in rows {
        q = q
            .bind(&r.id)
            .bind(&r.deck_id)
            .bind(&r.user_id)
            .bind(&r.role)
            .bind(&r.status)
            .bind(r.invited_by.as_deref())
            .bind(r.share_code.as_deref())
            .bind(r.server_rev);
    }
    let res = q.execute(executor).await?;
    Ok(res.rows_affected())
}

/// 全列回读（单 id；不存在返 None）。
pub async fn get_deck_member<'e, E>(
    executor: E,
    id: &str,
) -> Result<Option<DeckMemberRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    const SQL: &str = "SELECT id, deck_id, user_id, role, status, invited_by, share_code, \
         server_rev FROM deck_member WHERE id = ?";
    let row: Option<DeckMemberRow> = sqlx::query_as(SQL)
        .bind(id)
        .fetch_optional(executor)
        .await?;
    Ok(row)
}

/// 卡组成员册（按 deck_id 过滤；显式错开 updated_at 后按 updated_at 倒序）。
pub async fn list_members_by_deck<'e, E>(
    executor: E,
    deck_id: &str,
) -> Result<Vec<DeckMemberRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    const SQL: &str = "SELECT id, deck_id, user_id, role, status, invited_by, share_code, \
         server_rev FROM deck_member WHERE deck_id = ? ORDER BY updated_at DESC";
    let rows: Vec<DeckMemberRow> = sqlx::query_as(SQL)
        .bind(deck_id)
        .fetch_all(executor)
        .await?;
    Ok(rows)
}

/// 入组码查卡组（命中 idx_dm_code 部分索引：share_code 非空才建索引）。
pub async fn list_members_by_share_code<'e, E>(
    executor: E,
    share_code: &str,
) -> Result<Vec<DeckMemberRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    const SQL: &str = "SELECT id, deck_id, user_id, role, status, invited_by, share_code, \
         server_rev FROM deck_member WHERE share_code = ?";
    let rows: Vec<DeckMemberRow> = sqlx::query_as(SQL)
        .bind(share_code)
        .fetch_all(executor)
        .await?;
    Ok(rows)
}

/// 摘成员（硬删联结；幂等，不存在返 0 行；服务端 removed 语义由镜像 upsert 收敛）。
pub async fn unlink_deck_member<'e, E>(
    executor: E,
    deck_id: &str,
    user_id: &str,
) -> Result<u64, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let res = sqlx::query("DELETE FROM deck_member WHERE deck_id = ? AND user_id = ?")
        .bind(deck_id)
        .bind(user_id)
        .execute(executor)
        .await?;
    Ok(res.rows_affected())
}

// ====== card_deck_link（LRN-E21；卡片挂课时 0..1：一卡可挂多课时；uk_cdl 幂等锚） ======

/// card_deck_link 镜像行（created_at/updated_at 由 DB 自管，不入投影）。
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct CardDeckLinkRow {
    pub id: String,
    pub card_id: String,
    pub lesson_id: String,
    pub sort_index: i64,
    pub server_rev: i64,
}

const CDL_HEAD: &str = "INSERT INTO card_deck_link(id, card_id, lesson_id, sort_index, \
     server_rev, updated_at) VALUES";

/// 单行 5 个业务列占位（updated_at 走 strftime TXT_NOW）；按行数重复生成，绝不拼值。
const CDL_ROW: &str = "(?,?,?,?,?, strftime('%Y-%m-%dT%H:%M:%fZ','now'))";

const CDL_TAIL: &str = " \
     ON CONFLICT(id) DO UPDATE SET \
     card_id = excluded.card_id, lesson_id = excluded.lesson_id, \
     sort_index = excluded.sort_index, server_rev = excluded.server_rev, \
     updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now')";

/// 整批镜像 upsert（服务端刷新语义，created_at 不动，二次执行幂等）。
pub async fn upsert_card_deck_links<'e, E>(
    executor: E,
    rows: &[CardDeckLinkRow],
) -> Result<u64, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    if rows.is_empty() {
        return Ok(0);
    }
    let mut sql = String::from(CDL_HEAD);
    sql.push(' ');
    sql.push_str(CDL_ROW);
    for _ in 1..rows.len() {
        sql.push(',');
        sql.push_str(CDL_ROW);
    }
    sql.push_str(CDL_TAIL);
    let mut q = sqlx::query(&sql);
    for r in rows {
        q = q
            .bind(&r.id)
            .bind(&r.card_id)
            .bind(&r.lesson_id)
            .bind(r.sort_index)
            .bind(r.server_rev);
    }
    let res = q.execute(executor).await?;
    Ok(res.rows_affected())
}

/// 全列回读（单 id；不存在返 None）。
pub async fn get_card_deck_link<'e, E>(
    executor: E,
    id: &str,
) -> Result<Option<CardDeckLinkRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    const SQL: &str = "SELECT id, card_id, lesson_id, sort_index, server_rev \
         FROM card_deck_link WHERE id = ?";
    let row: Option<CardDeckLinkRow> = sqlx::query_as(SQL)
        .bind(id)
        .fetch_optional(executor)
        .await?;
    Ok(row)
}

/// 卡的挂靠课时清单（按 card_id 过滤；lesson_id 排序）。
pub async fn list_links_by_card<'e, E>(
    executor: E,
    card_id: &str,
) -> Result<Vec<CardDeckLinkRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    const SQL: &str = "SELECT id, card_id, lesson_id, sort_index, server_rev \
         FROM card_deck_link WHERE card_id = ? ORDER BY lesson_id";
    let rows: Vec<CardDeckLinkRow> = sqlx::query_as(SQL)
        .bind(card_id)
        .fetch_all(executor)
        .await?;
    Ok(rows)
}

/// 课时的挂卡清单（命中 idx_cdl_lesson；按 sort_index 升序）。
pub async fn list_links_by_lesson<'e, E>(
    executor: E,
    lesson_id: &str,
) -> Result<Vec<CardDeckLinkRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    const SQL: &str = "SELECT id, card_id, lesson_id, sort_index, server_rev \
         FROM card_deck_link WHERE lesson_id = ? ORDER BY sort_index";
    let rows: Vec<CardDeckLinkRow> = sqlx::query_as(SQL)
        .bind(lesson_id)
        .fetch_all(executor)
        .await?;
    Ok(rows)
}

/// 摘挂靠（硬删联结；幂等，不存在返 0 行；与 card.lesson_id 冗余快照并存，以本表为准）。
pub async fn unlink_card_deck_link<'e, E>(
    executor: E,
    card_id: &str,
    lesson_id: &str,
) -> Result<u64, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let res = sqlx::query("DELETE FROM card_deck_link WHERE card_id = ? AND lesson_id = ?")
        .bind(card_id)
        .bind(lesson_id)
        .execute(executor)
        .await?;
    Ok(res.rows_affected())
}

#[cfg(test)]
mod tests {
    use super::*;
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
}

// learn card repository (rule-22 split)
use super::common::{validate_tags_json, CardBrief};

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

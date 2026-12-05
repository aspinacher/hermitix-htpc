//! stats（M5-c，LRN-15）：复习统计业务层（今日到期/完成/正确率/留存/连续天数；任意区间本地聚合）。
//!
//! 契约锚（docs/需求文档/领域细分/学习领域/契约盘点.md）：
//! - GET /api/learn/stats（**D-LEARN-05 days 硬编码 7**，G5 缺口）→ 服务端 7 天为同步基线；
//!   本模块以本地 review_log + card 镜像聚合**任意区间**（周报/月报/自定义），补足 G5。
//! - 三口径与服务端 stats 一致：今日到期（due_at<=今日末）、今日完成（distinct cards
//!   graded today）、正确率（grade>=2 / 总评级数）——本地计算与服务端 stats 在 7 天
//!   窗口上应相等（差异计入对账，>5% 触发 Sm2 金样回归）。
//! - SC-L04 家长侧/孩子侧同源双读一致：按 Profile 隔离聚合（COM-06），本模块只出
//!   单 Profile 口径；跨 Profile 只读投影归督导视图（LRN-10/M6+），本期不建。
//! - 留存/连续天数：按本地 review_log reviewed_at 归日聚合；离线可用（缓存镜像）。
//!
//! 数据源：db::review（list_by_user 全量 + 本地聚合；append-only 表=统计唯一真相）。
//! 验收（LRN-15）：三口径与服务端 stats 一致；任意区间可出； streak 连续天数正确。

use chrono::{Duration as CDuration, NaiveDate, Utc};
use hermitix_net::Queue;
use serde::Deserialize;
use sqlx::SqlitePool;

use crate::client::{LearnClient, LearnError};
use crate::db::deck;
use crate::db::review::{self, ReviewLogRow};
use crate::decks::db_err;

/// 流水捞取上限（db::review::list_by_user 的 LIMIT；单 Profile 用量远低于此，
/// 触顶即视为超量，`log_limit_reached` 透出不假承诺）。
pub const LOG_SCAN: i64 = 100_000;

/// 服务端 days **硬编码 7**（D-LEARN-05）——7 天窗口是本地与服务端唯一可比区间
/// （盘点 §3：`stats` handler `int days = 7`，无客户端可控参数）。
pub const SERVER_WINDOW_DAYS: i64 = 7;

/// 对账容差：本地与服务端 7 天口径差异 >5% 触发 Sm2 金样回归（LRN-15 验收）。
pub const RECONCILE_TOLERANCE_PCT: f64 = 5.0;

/// 归日（本地 ISO 串前 10 位 = UTC 日；与服务端 MySQL `DATE(reviewed_at)` 同源可比，
/// 部署时区差 >5min 的漂移另计 LEARN-G12 对账）。
pub fn day_of(ts: &str) -> Option<NaiveDate> {
    let head = ts.get(..10).unwrap_or(ts);
    NaiveDate::parse_from_str(head, "%Y-%m-%d").ok()
}

/// 日的半开右界（`[day, next_day)` 归日；字符串可比序，与 DB TXT_NOW 格式同源）。
pub fn next_day_start(day: NaiveDate) -> String {
    (day + CDuration::days(1))
        .format("%Y-%m-%dT00:00:00")
        .to_string()
}

/// 区间是否含某日（半开 `[from, to)`：含 from、不含 to，跨区间查询不重不漏）。
pub fn day_in_range(day: NaiveDate, from: NaiveDate, to: NaiveDate) -> bool {
    day >= from && day < to
}

/// 单日/区间合计三口径（与盘点 §3 服务端口径逐字同义）。
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct DayMetrics {
    /// 到期口径：`due_at <` 当日右界（= 当日末端点含边界）。仅「今日」有意义。
    pub due: usize,
    /// 完成口径：当日 distinct cards graded。
    pub completed: usize,
    /// 总评级数。
    pub grades: i64,
    /// 正确数（grade>=2）。
    pub correct: i64,
}

impl DayMetrics {
    /// 正确率百分值（总评级数为 0 → 0.0，不除零、不假承诺）。
    pub fn accuracy_pct(&self) -> f64 {
        if self.grades <= 0 {
            0.0
        } else {
            self.correct as f64 / self.grades as f64 * 100.0
        }
    }
}

/// 逐日流水（服务端口径 `{day,reviews,correct}` 同义；零评级日不出键=GROUP BY 同构）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DayTally {
    pub day: NaiveDate,
    pub reviews: i64,
    pub correct: i64,
}

/// 任意区间统计（本地 review_log + card 镜像聚合；离线可用）。
#[derive(Debug, Clone, PartialEq)]
pub struct RangeStats {
    pub from: NaiveDate,
    /// 半开右界（不含当日）。
    pub to: NaiveDate,
    /// 今日（`to-1` 的末端点口径；由调用方 `today` 决定）。
    pub today: NaiveDate,
    /// 区间合计（`due` 字段=今日到期口径）。
    pub total: DayMetrics,
    /// 逐日流水（按日升序）。
    pub daily: Vec<DayTally>,
    /// 留存：区间内有评级的去重天数（离线可算，服务端无此字段，G14 兜底）。
    pub retention_days: i64,
    /// 连续 streak（自 today 往前连续评级天数；today 无评级=0，诚实口径）。
    pub streak: i64,
    /// 流水捞取触顶（list_by_user LIMIT）= 统计口径不完整标记。
    pub log_limit_reached: bool,
}

/// 正确率百分值（纯函数：grade>=2 / 总评级数；空输入 0.0）。
pub fn accuracy_pct(grades: i64, correct: i64) -> f64 {
    if grades <= 0 {
        0.0
    } else {
        correct as f64 / grades as f64 * 100.0
    }
}

/// 逐日聚合（纯函数：review_log reviewed_at 归日；半开区间；零评级日不出键）。
pub fn tally_days(logs: &[ReviewLogRow], from: NaiveDate, to: NaiveDate) -> Vec<DayTally> {
    let mut out: Vec<DayTally> = Vec::new();
    for log in logs {
        let Some(day) = day_of(&log.reviewed_at) else {
            continue;
        };
        if !day_in_range(day, from, to) {
            continue;
        }
        if let Some(slot) = out.iter_mut().find(|d| d.day == day) {
            slot.reviews += 1;
            if log.grade >= 2 {
                slot.correct += 1;
            }
        } else {
            out.push(DayTally {
                day,
                reviews: 1,
                correct: i64::from(log.grade >= 2),
            });
        }
    }
    out.sort_by_key(|d| d.day);
    out
}

/// distinct cards（纯函数：按 card_id 去重计数）。
pub fn distinct_cards<'a>(ids: impl IntoIterator<Item = &'a str>) -> usize {
    let mut seen = std::collections::HashSet::new();
    for id in ids {
        seen.insert(id);
    }
    seen.len()
}

/// 今日到期张数（纯函数：`due_at <` 次日 00:00 字符串可比序；tombstone 由调用方排除）。
pub fn due_today_count(cards: &[crate::db::deck::CardRow], today: NaiveDate) -> usize {
    let bound = next_day_start(today);
    cards
        .iter()
        .filter(|c| !c.deleted && !c.due_at.is_empty() && c.due_at.as_str() < bound.as_str())
        .count()
}

/// 连续 streak（纯函数：自 today 往前连续有评级的天数；today 无评级=0）。
pub fn streak_days(logs: &[ReviewLogRow], today: NaiveDate) -> i64 {
    let days: std::collections::HashSet<NaiveDate> =
        logs.iter().filter_map(|l| day_of(&l.reviewed_at)).collect();
    let mut cursor = today;
    let mut streak = 0i64;
    while days.contains(&cursor) {
        streak += 1;
        match cursor.checked_sub_signed(CDuration::days(1)) {
            Some(prev) => cursor = prev,
            None => break,
        }
    }
    streak
}

/// 单日 metrics（纯函数：到期/完成/评级数/正确数四口径一次算齐）。
pub fn day_metrics(
    logs: &[ReviewLogRow],
    cards: &[crate::db::deck::CardRow],
    day: NaiveDate,
) -> DayMetrics {
    let todays: Vec<&ReviewLogRow> = logs
        .iter()
        .filter(|l| day_of(&l.reviewed_at) == Some(day))
        .collect();
    DayMetrics {
        due: due_today_count(cards, day),
        completed: distinct_cards(todays.iter().map(|l| l.card_id.as_str())),
        grades: todays.len() as i64,
        correct: todays.iter().filter(|l| l.grade >= 2).count() as i64,
    }
}

/// 镜像卡片装载（按卡组遍历复用仓储；只收本用户、非 tombstone——
/// db 层 `list_cards_by_deck` 已按 deck+card 双属主过滤，D-BOO-01 同族 RT-7 口径）。
async fn load_cards(
    pool: &SqlitePool,
    user_id: &str,
) -> Result<Vec<crate::db::deck::CardRow>, LearnError> {
    let decks = deck::list_decks_by_user(pool, user_id)
        .await
        .map_err(db_err)?;
    let mut out = Vec::new();
    for d in &decks {
        let rows = deck::list_cards_by_deck(pool, user_id, &d.id)
            .await
            .map_err(db_err)?;
        out.extend(rows);
    }
    Ok(out)
}

/// 任意区间统计（本地聚合主入口；`today` 由调用方注入保证可测）。
pub async fn summary_at(
    pool: &SqlitePool,
    user_id: &str,
    from: NaiveDate,
    to: NaiveDate,
    today: NaiveDate,
) -> Result<RangeStats, LearnError> {
    let logs = review::list_by_user(pool, user_id, LOG_SCAN)
        .await
        .map_err(db_err)?;
    let cards = load_cards(pool, user_id).await?;
    Ok(summarize(&logs, &cards, from, to, today))
}

/// 今日统计（today = 本机 UTC 今日；半开区间 `[today, today+1)`）。
pub async fn summary(
    pool: &SqlitePool,
    user_id: &str,
    from: NaiveDate,
    to: NaiveDate,
) -> Result<RangeStats, LearnError> {
    summary_at(pool, user_id, from, to, Utc::now().date_naive()).await
}

/// 纯聚合（编排分层：输入已装载的行，零 IO；单测直接喂造的行）。
pub fn summarize(
    logs: &[ReviewLogRow],
    cards: &[crate::db::deck::CardRow],
    from: NaiveDate,
    to: NaiveDate,
    today: NaiveDate,
) -> RangeStats {
    let daily = tally_days(logs, from, to);
    let total = day_metrics(logs, cards, today);
    RangeStats {
        from,
        to,
        today,
        total,
        retention_days: distinct_days(logs, from, to),
        streak: streak_days(logs, today),
        log_limit_reached: logs.len() as i64 >= LOG_SCAN,
        daily,
    }
}

/// 留存（纯函数：区间内有评级的去重天数）。
pub fn distinct_days(logs: &[ReviewLogRow], from: NaiveDate, to: NaiveDate) -> i64 {
    let mut days = std::collections::HashSet::new();
    for log in logs {
        if let Some(day) = day_of(&log.reviewed_at) {
            if day_in_range(day, from, to) {
                days.insert(day);
            }
        }
    }
    days.len() as i64
}

// ====== 服务端 7 天口径对账（D-LEARN-05：本地补足任意区间，7 天窗口必须与服务端相等）=====

/// GET /api/learn/stats 响应（盘点 §3：`{days,items:[{day,reviews,correct}]}`，days 硬编码 7）。
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerStatsDto {
    #[serde(default)]
    pub days: i64,
    #[serde(default)]
    pub items: Vec<ServerDayDto>,
}

/// 服务端单日流水行（`dailyStats` XML：`day/reviews/correct` 三列）。
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct ServerDayDto {
    pub day: String,
    #[serde(default)]
    pub reviews: i64,
    #[serde(default)]
    pub correct: i64,
}

/// 拉取服务端 7 天统计（Host 信封；只作对账基线，不作本地统计输入）。
pub async fn fetch_server_stats(client: &LearnClient) -> Result<ServerStatsDto, LearnError> {
    client.get("/api/learn/stats", Queue::Background).await
}

/// 7 天窗口起点（服务端 `reviewed_at >= DATE_SUB(CURDATE(), INTERVAL 7 DAY)` 同义）。
pub fn server_window_from(today: NaiveDate) -> NaiveDate {
    today - CDuration::days(SERVER_WINDOW_DAYS)
}

/// 对账报告（本地 7 天 vs 服务端 7 天：差异率 >5% 触发 Sm2 金样回归）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ReconcileReport {
    pub local_reviews: i64,
    pub server_reviews: i64,
    pub local_correct: i64,
    pub server_correct: i64,
    /// |server-local| / server × 100（server=0 且 local=0 → 0；server=0 而 local>0 → 100）。
    pub drift_pct: f64,
    pub agrees: bool,
}

/// 对账（纯函数：合计口径 + 服务端出现的每日逐日比对；任一不一致即不agree）。
pub fn reconcile(local: &[DayTally], server: &[ServerDayDto]) -> ReconcileReport {
    let local_reviews: i64 = local.iter().map(|d| d.reviews).sum();
    let local_correct: i64 = local.iter().map(|d| d.correct).sum();
    let server_reviews: i64 = server.iter().map(|d| d.reviews).sum();
    let server_correct: i64 = server.iter().map(|d| d.correct).sum();
    let drift_pct = if server_reviews == 0 {
        if local_reviews == 0 {
            0.0
        } else {
            100.0
        }
    } else {
        (server_reviews - local_reviews).unsigned_abs() as f64 / server_reviews as f64 * 100.0
    };
    let mut agrees = drift_pct <= RECONCILE_TOLERANCE_PCT && local_correct == server_correct;
    // 服务端出现的每日键必须在本地逐日等值（漏记/多记都算出账）。
    for item in server {
        match local.iter().find(|d| d.day.to_string() == item.day) {
            Some(day) if day.reviews == item.reviews && day.correct == item.correct => {}
            _ => agrees = false,
        }
    }
    ReconcileReport {
        local_reviews,
        server_reviews,
        local_correct,
        server_correct,
        drift_pct,
        agrees,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::deck::CardRow;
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
                String::from("at-stats"),
                Some(String::from("rt-stats")),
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
        serde_json::json!({"code":"ok","message":"","traceId":"t-stats","data":data}).to_string()
    }

    fn log(id: &str, card_id: &str, reviewed_at: &str, grade: i64) -> ReviewLogRow {
        ReviewLogRow {
            id: id.into(),
            card_id: card_id.into(),
            user_id: String::from("u1"),
            grade,
            elapsed_ms: Some(1000),
            prev_ease: Some(250),
            prev_interval_days: Some(0),
            next_ease: Some(250),
            next_interval_days: Some(1),
            due_at: Some(reviewed_at.into()),
            reviewed_at: reviewed_at.into(),
            source: String::from("client"),
            batch_id: None,
        }
    }

    fn card(id: &str, due_at: &str, deleted: bool) -> CardRow {
        CardRow {
            id: id.into(),
            deck_id: String::from("d1"),
            user_id: String::from("u1"),
            front: format!("面-{id}"),
            back: String::from("背"),
            tags_json: None,
            lesson_id: None,
            ease: 250,
            interval_days: 1,
            due_at: due_at.into(),
            lapses: 0,
            last_grade: None,
            last_reviewed_at: None,
            share_code: None,
            server_rev: 0,
            deleted,
            deleted_at: None,
        }
    }

    fn day(m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 11, d)
            .filter(|_| m == 11)
            .or_else(|| NaiveDate::from_ymd_opt(2026, 12, d).filter(|_| m == 12))
            .expect("date")
    }

    /// 任意区间查询：周报/月报/自定义区间各自口径（半开区间不重不漏）。
    #[tokio::test]
    async fn any_range_query_week_month_custom() {
        // 11-01..11-20 每天两条评级（grade 交替 3/1）。
        let mut logs = Vec::new();
        for n in 1u32..=20 {
            // 每天两条（grade 交替 3/1），card 轮换取 3 张。
            logs.push(log(
                &format!("r{n}a"),
                &format!("k{}", n % 3),
                &format!("2026-11-{n:02}T09:00:00.000Z"),
                if n % 2 == 0 { 3 } else { 1 },
            ));
            logs.push(log(
                &format!("r{n}b"),
                &format!("k{}", (n + 1) % 3),
                &format!("2026-11-{n:02}T19:00:00.000Z"),
                if n % 2 == 0 { 3 } else { 1 },
            ));
        }
        let p = pool().await;
        for l in &logs {
            review::append(&p, l).await.expect("append");
        }
        // 周口径：11-01（含）..11-08（不含）= 7 天 × 2 条。
        let week = summary_at(&p, "u1", day(11, 1), day(11, 8), day(11, 8))
            .await
            .expect("week");
        assert_eq!(week.daily.len(), 7);
        assert_eq!(
            week.daily.iter().map(|x| x.reviews).sum::<i64>(),
            14,
            "7 天×2 条"
        );
        assert_eq!(week.retention_days, 7);
        // 正确数：偶数日 grade=3 → 11-02/04/06 三天各 2 条。
        assert_eq!(week.daily.iter().map(|x| x.correct).sum::<i64>(), 6);
        // 月口径：11-01..12-01 = 20 天。
        let month = summary_at(&p, "u1", day(11, 1), day(12, 1), day(11, 30))
            .await
            .expect("month");
        assert_eq!(month.daily.len(), 20);
        assert_eq!(
            month.daily.iter().map(|x| x.reviews).sum::<i64>(),
            40,
            "20 天×2 条"
        );
        assert_eq!(month.total.grades, 0, "today=11-30 无评级");
        // 自定义区间：11-10..11-13（半开，不含 13 日）= 3 天 6 条。
        let custom = summary_at(&p, "u1", day(11, 10), day(11, 13), day(11, 20))
            .await
            .expect("custom");
        assert_eq!(
            custom
                .daily
                .iter()
                .map(|d| d.day.to_string())
                .collect::<Vec<_>>(),
            vec!["2026-11-10", "2026-11-11", "2026-11-12"]
        );
        assert_eq!(custom.daily.iter().map(|x| x.reviews).sum::<i64>(), 6);
        assert!(!custom.log_limit_reached);
    }

    /// 三口径：今日到期 / 今日完成（distinct cards）/ 正确率（grade>=2 / 总评级数）。
    #[tokio::test]
    async fn three_metrics_due_completed_accuracy() {
        let p = pool().await;
        // 四个卡组的到期卡（今日内）+ 两个非今日 + 一个 tombstone。
        sqlx::query("INSERT INTO deck(id,user_id,name) VALUES('d1','u1','卡组一')")
            .execute(&p)
            .await
            .unwrap();
        sqlx::query("INSERT INTO deck(id,user_id,name) VALUES('d2','u1','卡组二')")
            .execute(&p)
            .await
            .unwrap();
        let seed = |id: &str, deck_id: &str, due_at: &str, deleted: bool| CardRow {
            id: id.into(),
            deck_id: deck_id.into(),
            user_id: String::from("u1"),
            front: format!("面{id}"),
            back: String::from("背"),
            tags_json: None,
            lesson_id: None,
            ease: 250,
            interval_days: 1,
            due_at: due_at.into(),
            lapses: 0,
            last_grade: None,
            last_reviewed_at: None,
            share_code: None,
            server_rev: 0,
            deleted,
            deleted_at: None,
        };
        deck::upsert_cards(
            &p,
            &[
                seed("c1", "d1", "2026-11-29T08:00:00.000Z", false),
                seed("c2", "d1", "2026-11-29T23:59:59.999Z", false),
                seed("c3", "d2", "2026-11-28T00:00:00.000Z", false),
                // 明天到期 → 今日口径不含。
                seed("c4", "d2", "2026-11-30T00:00:00.000Z", false),
                // tombstone → 不含。
                seed("c5", "d1", "2026-11-29T12:00:00.000Z", true),
            ],
        )
        .await
        .unwrap();
        // 今日评级：c1 三次（grade 2/3/1，distinct=1）+ c2 一次（grade 0）。
        for (id, ts, grade) in [
            ("c1", "2026-11-29T09:00:00.000Z", 2i64),
            ("c1", "2026-11-29T10:00:00.000Z", 3),
            ("c1", "2026-11-29T11:00:00.000Z", 1),
            ("c2", "2026-11-29T12:00:00.000Z", 0),
        ] {
            review::append(&p, &log(&format!("rl-{id}-{ts}"), id, ts, grade))
                .await
                .unwrap();
        }
        let stats = summary_at(&p, "u1", day(11, 29), day(11, 30), day(11, 29))
            .await
            .expect("stats");
        assert_eq!(
            stats.total.due, 3,
            "今日到期：c1/c2/c3（不含明天与 tombstone）"
        );
        assert_eq!(stats.total.completed, 2, "distinct cards graded today");
        assert_eq!(stats.total.grades, 4);
        assert_eq!(stats.total.correct, 2, "grade>=2 共 2 条");
        assert_eq!(stats.total.accuracy_pct(), 50.0);
        assert_eq!(stats.streak, 1, "仅今日连续");
        assert_eq!(stats.retention_days, 1);
        // 正确率纯函数零除保护。
        assert_eq!(accuracy_pct(0, 0), 0.0);
        assert_eq!(accuracy_pct(4, 2), 50.0);
    }

    /// 7 天窗口：本地聚合与服务端 stats 逐日/合计完全一致（对账 agrees、drift 0）。
    #[tokio::test]
    async fn server_seven_day_window_matches_local() {
        let p = pool().await;
        // 近 7 日（含今天）每天一条评级。
        let today = day(11, 29);
        for back in 0i64..7 {
            let ts_day = today - CDuration::days(back);
            review::append(
                &p,
                &log(
                    &format!("w{back}"),
                    "c1",
                    &format!("{ts_day}T09:00:00.000Z"),
                    if back % 2 == 0 { 3 } else { 2 },
                ),
            )
            .await
            .unwrap();
        }
        let local = summary_at(
            &p,
            "u1",
            server_window_from(today),
            today + CDuration::days(1),
            today,
        )
        .await
        .expect("local");
        assert_eq!(local.daily.len(), 7);
        let server_items: Vec<serde_json::Value> = local
            .daily
            .iter()
            .map(|t| serde_json::json!({"day": t.day.to_string(), "reviews": t.reviews, "correct": t.correct}))
            .collect();
        // 服务端同 7 天回包 → 完全一致。
        let mut server = mockito::Server::new_async().await;
        let m = server
            .mock("GET", "/api/learn/stats")
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(envelope(
                serde_json::json!({"days": 7, "items": server_items}),
            ))
            .expect(1)
            .create_async()
            .await;
        let client = logged_client(&server).await;
        let pulled = fetch_server_stats(&client).await.expect("stats");
        assert_eq!(pulled.days, 7);
        let report = reconcile(&local.daily, &pulled.items);
        assert!(report.agrees, "{report:?}");
        assert_eq!(report.drift_pct, 0.0);
        assert_eq!(report.local_reviews, 7);
        assert_eq!(report.server_reviews, 7);
        assert_eq!(report.local_correct, 7, "grade 3/2 均 >=2");
        m.assert_async().await;

        // 服务端漂移 >5%（本地 7、服务端 3）→ 不 agree（触发金样回归）。
        let skewed = vec![ServerDayDto {
            day: today.to_string(),
            reviews: 3,
            correct: 2,
        }];
        let bad = reconcile(&local.daily, &skewed);
        assert!(!bad.agrees);
        assert!(bad.drift_pct > RECONCILE_TOLERANCE_PCT);
    }

    /// streak：连续评级累计；断日归零（不含今天的情形按诚实口径=0）。
    #[tokio::test]
    async fn streak_consecutive_and_broken() {
        let p = pool().await;
        // 11-29/28/27 连续三天。
        for back in 0i64..3 {
            let ts_day = day(11, 29) - CDuration::days(back);
            review::append(
                &p,
                &log(
                    &format!("s{back}"),
                    "c1",
                    &format!("{ts_day}T09:00:00.000Z"),
                    2,
                ),
            )
            .await
            .unwrap();
        }
        let stats = summary_at(&p, "u1", day(11, 20), day(11, 30), day(11, 29))
            .await
            .expect("stats");
        assert_eq!(stats.streak, 3);
        // 今天没评（today=11-30）→ streak 归零（诚实口径，不把昨天算连续）。
        let gap = summary_at(&p, "u1", day(11, 20), day(12, 1), day(11, 30))
            .await
            .expect("gap");
        assert_eq!(gap.streak, 0);
        // 纯函数：断日重续（缺 11-27）。
        let logs = vec![
            log("a", "c1", "2026-11-29T01:00:00.000Z", 3),
            log("b", "c1", "2026-11-28T01:00:00.000Z", 3),
            log("c", "c1", "2026-11-26T01:00:00.000Z", 1),
        ];
        assert_eq!(streak_days(&logs, day(11, 29)), 2);
        assert_eq!(streak_days(&logs, day(11, 27)), 0);
        assert_eq!(streak_days(&[], day(11, 29)), 0);
    }

    /// 空数据零值（无流水/无卡组 → 全零、零除保护、log_limit 未触顶）。
    #[tokio::test]
    async fn empty_data_yields_zero_values() {
        let p = pool().await;
        let stats = summary_at(&p, "u1", day(11, 1), day(11, 30), day(11, 29))
            .await
            .expect("stats");
        assert_eq!(stats.daily.len(), 0);
        assert_eq!(stats.total, DayMetrics::default());
        assert_eq!(stats.total.accuracy_pct(), 0.0);
        assert_eq!(stats.retention_days, 0);
        assert_eq!(stats.streak, 0);
        assert!(!stats.log_limit_reached);
        // 别人的流水不掺入（COM-06 单 Profile 口径）。
        review::append(&p, &log("x1", "k9", "2026-11-29T09:00:00.000Z", 3))
            .await
            .unwrap();
        let other = summary_at(&p, "u2", day(11, 1), day(11, 30), day(11, 29))
            .await
            .expect("other");
        assert_eq!(other.total.grades, 0, "按 user_id 隔离聚合");
    }

    /// 今日末端点含边界：23:59:59.999 计入、次日 00:00:00 不计入（字符串可比序）。
    #[tokio::test]
    async fn today_due_day_end_boundary_inclusive() {
        let p = pool().await;
        sqlx::query("INSERT INTO deck(id,user_id,name) VALUES('d1','u1','卡组')")
            .execute(&p)
            .await
            .unwrap();
        deck::upsert_cards(
            &p,
            &[
                card("c-edge", "2026-11-29T23:59:59.999Z", false),
                card("c-mid", "2026-11-29T12:00:00.000Z", false),
                card("c-next", "2026-11-30T00:00:00.000Z", false),
                card("c-next2", "2026-11-30T00:00:00Z", false),
                card("c-yesterday", "2026-11-28T23:59:59.999Z", false),
            ],
        )
        .await
        .unwrap();
        let cards = load_cards(&p, "u1").await.expect("cards");
        assert_eq!(cards.len(), 5);
        assert_eq!(
            due_today_count(&cards, day(11, 29)),
            3,
            "23:59:59.999 边界计入、昨日到期（已到期）计入、次日 00:00 两条不计入"
        );
        assert_eq!(due_today_count(&cards, day(11, 28)), 1);
        assert_eq!(
            due_today_count(&cards, day(11, 30)),
            5,
            "12-01 前全部已到期"
        );
        assert_eq!(due_today_count(&[], day(11, 29)), 0);
        // 半开区间边界：11-29 当日计入、11-30 不计入。
        assert!(day_in_range(day(11, 29), day(11, 29), day(11, 30)));
        assert!(!day_in_range(day(11, 30), day(11, 29), day(11, 30)));
        // 归日解析（含无毫秒/无时区尾两种服务端形态）。
        assert_eq!(day_of("2026-11-29T09:00:00.000Z"), Some(day(11, 29)));
        assert_eq!(day_of("2026-11-29T09:00:00"), Some(day(11, 29)));
        assert_eq!(day_of("2026-11-29"), Some(day(11, 29)));
        assert_eq!(day_of("garbage"), None);
    }

    /// 服务端口径 DTO 解析（days 硬编码 7 + items camelCase snake 混排容缺）。
    #[tokio::test]
    async fn server_stats_dto_parsing_shapes() {
        let mut server = mockito::Server::new_async().await;
        let m = server
            .mock("GET", "/api/learn/stats")
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(envelope(serde_json::json!({
                "days": 7,
                "items": [
                    {"day": "2026-11-27", "reviews": 4, "correct": 3},
                    {"day": "2026-11-28", "reviews": 1, "correct": 0}
                ]
            })))
            .expect(1)
            .create_async()
            .await;
        let client = logged_client(&server).await;
        let dto = fetch_server_stats(&client).await.expect("stats");
        assert_eq!(dto.days, SERVER_WINDOW_DAYS);
        assert_eq!(dto.items.len(), 2);
        assert_eq!(dto.items[0].reviews, 4);
        assert_eq!(dto.items[0].correct, 3);
        // 缺列容缺（reviews 缺省 0，不炸）。
        let nonempty = ServerDayDto {
            day: String::from("2026-11-29"),
            reviews: 3,
            correct: 2,
        };
        let report = reconcile(&[], std::slice::from_ref(&nonempty));
        assert!(!report.agrees, "本地空、服务端有量 → 出账");
        assert_eq!(report.drift_pct, 100.0);
        // 缺失列容缺（deserialize 时缺 reviews/correct → 0，不炸）。
        let defaulted: ServerDayDto =
            serde_json::from_value(serde_json::json!({"day": "2026-11-29"})).expect("容缺");
        assert_eq!((defaulted.reviews, defaulted.correct), (0, 0));
        // 双空 → 一致零漂移。
        let both_empty = reconcile(&[], &[]);
        assert!(both_empty.agrees);
        assert_eq!(both_empty.drift_pct, 0.0);
        m.assert_async().await;
    }
}

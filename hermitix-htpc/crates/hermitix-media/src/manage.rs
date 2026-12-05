//! manage（批次 C-1/C-2：视频域管理面）：关键词检索过滤 / 批量归类与删除 /
//! 访问统计聚合。
//!
//! 定位（设计基线 `docs/需求文档/领域细分/视频领域/分类管理模块.md` 即本仓
//! docs 契约盘点同域目录；下称「分类管理模块设计」）：本模块全部为**零服务端
//! 变更**能力——服务端无批量端点、无 q 检索参数、无统计端点，三者均由客户端
//! 在既有 verified 端点（MEDIA-24/25/42）之上兑现：
//! - 检索=本地内存过滤（D-C-04）：Refresh 已加载全量条目上执行，零网络往返；
//! - 批量=客户端串行 + 错误汇总（D-C-05）：逐条 `update_media`/`delete_media`，
//!   部分失败显式汇报，**不原子不回滚**（与「服务端先写成功→本地同调用刷新」
//!   家族口径一致）；
//! - 统计=history 客户端聚合（D-C-06）：聚合键=item_id，join 本地标题展示。
//!
//! 纯函数与执行函数分层：纯函数（split_keywords/item_matches_keyword/
//! filter_by_keyword/aggregate_play_stats/join_stat_titles/BatchOpSummary::
// summary_line）全部可单测；执行函数（batch_*）串行驱动 client+pool。
//!
//! 契约边界（盘点口径）：MEDIA-24 PUT 请求体缺 `category_id` 即**保留原值**
//! （`MediaEndpoints.java:333` 三目兜底）——服务端无法表达「清空分类」，
//! 故批量归类目标恒为 `Some`；None 目标由调用方先行拦截（禁发必失败的空转
//! 请求，同 CategoryCreateBody::validate 的客户端先行口径），并作为 P2 缺口
//! 上报「PUT 增加 category_id=null 显式清空语义」。

use std::collections::HashMap;

use hermitix_net::Queue;
use sqlx::SqlitePool;

use crate::client::{MediaClient, MediaError};
use crate::db;
use crate::detail::{delete_media, update_media};
use crate::history::PlaybackRecordDto;
use crate::library::{db_err, MediaItemDto};

/// 访问统计的 history 拉取条数（客户端基础设施常量：服务端 clamp 1..500，
/// 取 200 覆盖近月播放足够聚合展示；非业务配置，反硬编码纪律不设为可调项）。
pub const STATS_HISTORY_LIMIT: i64 = 200;

/// 关键词空白分词 + 小写化（纯函数）：多词元 ALL 语义的前置；
/// 空词元剔除（「a  b」→ ["a","b"]；全空白 → 空 Vec=全量不过滤）。
pub fn split_keywords(keyword: &str) -> Vec<String> {
    keyword
        .split_whitespace()
        .map(|token| token.to_lowercase())
        .collect()
}

/// 单条目关键词命中（纯函数）：title / title_raw / object_key 三列子串匹配，
/// 大小写不敏感（两端小写化）。优先级与 `MediaItemDto::display_title` 展示序一致。
pub fn item_matches_keyword(item: &MediaItemDto, keyword_lower: &str) -> bool {
    if keyword_lower.is_empty() {
        return true; // 空词=全量（调用方 split_keywords 空 Vec 的语义同点）
    }
    let hit = |value: Option<&String>| {
        value
            .map(|text| text.to_lowercase().contains(keyword_lower))
            .unwrap_or(false)
    };
    hit(item.title.as_ref()) || hit(item.title_raw.as_ref()) || hit(item.object_key.as_ref())
}

/// 列表关键词过滤（纯函数）：词元 ALL 语义（每个词元都须命中才保留）；
/// 空关键词/空白关键词=原样全量返回（防呆：不因空词清空列表）。
pub fn filter_by_keyword<'a>(items: &'a [MediaItemDto], keyword: &str) -> Vec<&'a MediaItemDto> {
    let tokens = split_keywords(keyword);
    items
        .iter()
        .filter(|item| tokens.iter().all(|token| item_matches_keyword(item, token)))
        .collect()
}

/// 批量操作结果（串行执行 + 错误汇总；D-C-05 部分失败语义）。
/// `failures` = (media_id, 人读原因)，顺序=执行顺序，供 UI 逐条展示归因。
#[derive(Debug, Clone, PartialEq)]
pub struct BatchOpSummary {
    pub total: usize,
    pub succeeded: usize,
    pub failures: Vec<(String, String)>,
}

impl BatchOpSummary {
    /// 全新结果（调用方按执行过程中继累积）。
    pub fn new(total: usize) -> Self {
        Self {
            total,
            succeeded: 0,
            failures: Vec::new(),
        }
    }

    /// 记录一次成功。
    pub fn record_ok(&mut self) {
        self.succeeded += 1;
    }

    /// 记录一次失败（id + 人读原因；不中断后续执行）。
    pub fn record_failure(&mut self, id: &str, message: String) {
        self.failures.push((id.to_string(), message));
    }

    /// 全部成功（无失败）。
    pub fn is_all_ok(&self) -> bool {
        self.failures.is_empty()
    }

    /// 人读汇总行（UI 反馈行直接展示）：
    /// 全成功=「N 项全部成功」；部分失败=「N/M 成功；失败：id(原因); …」；
    /// 全失败=「0/M 成功；失败：id(原因); …」。
    pub fn summary_line(&self) -> String {
        if self.is_all_ok() {
            return format!("{} 项全部成功", self.total);
        }
        let mut line = format!("{}/{} 成功", self.succeeded, self.total);
        line.push_str("；失败：");
        let details: Vec<String> = self
            .failures
            .iter()
            .map(|(id, message)| format!("{id}（{message}）"))
            .collect();
        line.push_str(&details.join("；"));
        line
    }
}

/// 批量归类（串行；D-C-05）：逐条 `update_media(title=None, category_id=Some)`，
/// 服务端先写成功 → 本地 `set_item_category` 同调用刷新（不回滚语义）；
/// 单条失败不中断，收集 (id, MediaError::user_message) 继续。
///
/// `category_id=None`（清空分类）由本函数先行拦截：MEDIA-24 body 缺
/// category_id 即保留原值（`MediaEndpoints.java:333`），服务端无法表达清空，
/// 发请求必然是无变化空转——禁假功能，直接显式失败并指向 P2 缺口。
pub async fn batch_assign_category(
    client: &MediaClient,
    pool: &SqlitePool,
    media_ids: &[String],
    category_id: Option<&str>,
) -> Result<BatchOpSummary, MediaError> {
    let Some(target) = category_id else {
        return Err(MediaError::Validation(
            "服务端契约暂不支持清空分类（MEDIA-24：body 缺 category_id 即保留原值；P2 缺口）"
                .into(),
        ));
    };
    let mut summary = BatchOpSummary::new(media_ids.len());
    for id in media_ids {
        match update_media(client, id, None, Some(target)).await {
            Ok(_) => {
                // 本地同调用刷新：服务端已写成功，不回滚语义（cache 家族口径）。
                db::items::set_item_category(pool, id, Some(target))
                    .await
                    .map_err(db_err)?;
                summary.record_ok();
            }
            Err(error) => summary.record_failure(id, error.user_message()),
        }
    }
    Ok(summary)
}

/// 批量删除（串行；D-C-05）：逐条 `delete_media`（服务端 200 状态对象 +
/// 本地 soft-delete 已由 detail::delete_media 内部收口）；`purge_object`
/// 透传（默认 false=仅登记删除，真实对象保留）。单条失败不中断。
pub async fn batch_delete_media(
    client: &MediaClient,
    pool: &SqlitePool,
    media_ids: &[String],
    purge_object: bool,
) -> Result<BatchOpSummary, MediaError> {
    let mut summary = BatchOpSummary::new(media_ids.len());
    for id in media_ids {
        match delete_media(client, pool, id, purge_object).await {
            Ok(_) => summary.record_ok(),
            Err(error) => summary.record_failure(id, error.user_message()),
        }
    }
    Ok(summary)
}

/// 单条目播放统计（聚合单元）：计数 + 最近播放（服务端 ISO-8601 原样）+
/// 累计播放位置（进度参考，非UI事实展示的必要列，聚合时一并给出）。
#[derive(Debug, Clone, PartialEq)]
pub struct PlayStat {
    pub media_id: String,
    pub play_count: usize,
    pub last_played_at: Option<String>,
    pub total_position: i64,
}

/// history 记录 → 播放统计聚合（纯函数；D-C-06）：
/// 聚合键=item_id；排序=play_count 降序 → last_played_at 字典序降序
/// （ISO-8601 同时钟文本可字典比较；None 排后）。
pub fn aggregate_play_stats(records: &[PlaybackRecordDto]) -> Vec<PlayStat> {
    let mut order: Vec<String> = Vec::new();
    let mut table: HashMap<String, PlayStat> = HashMap::new();
    for rec in records {
        let entry = table.entry(rec.item_id.clone()).or_insert_with(|| {
            order.push(rec.item_id.clone());
            PlayStat {
                media_id: rec.item_id.clone(),
                play_count: 0,
                last_played_at: None,
                total_position: 0,
            }
        });
        entry.play_count += 1;
        entry.total_position += rec.position_seconds.unwrap_or(0);
        // 最近播放：新记录覆盖（服务端顺序不保证时按字符串最大值取，稳妥）。
        if let Some(at) = &rec.last_played_at {
            let replace = entry
                .last_played_at
                .as_ref()
                .map(|old| at.as_str() > old.as_str())
                .unwrap_or(true);
            if replace {
                entry.last_played_at = Some(at.clone());
            }
        }
    }
    let mut stats: Vec<PlayStat> = order
        .into_iter()
        .map(|id| table.remove(&id).unwrap())
        .collect();
    stats.sort_by(|a, b| {
        b.play_count
            .cmp(&a.play_count)
            .then_with(|| b.last_played_at.cmp(&a.last_played_at))
    });
    stats
}

/// 统计展示行（join 本地标题）：未缓存条目回落 media_id（UI 标注未缓存）。
#[derive(Debug, Clone, PartialEq)]
pub struct PlayStatView {
    pub media_id: String,
    pub title: String,
    pub play_count: usize,
    pub last_played_at: Option<String>,
}

/// 统计 join 标题（纯函数）：titles 缺键时回落 media_id。
pub fn join_stat_titles(stats: &[PlayStat], titles: &HashMap<String, String>) -> Vec<PlayStatView> {
    stats
        .iter()
        .map(|stat| {
            let title = titles
                .get(&stat.media_id)
                .cloned()
                .unwrap_or_else(|| stat.media_id.clone());
            PlayStatView {
                media_id: stat.media_id.clone(),
                title,
                play_count: stat.play_count,
                last_played_at: stat.last_played_at.clone(),
            }
        })
        .collect()
}

/// MEDIA-42：统计用 history 拉取（limit=STATS_HISTORY_LIMIT；数组直出——
/// 禁按 page/size 解析，D-MEDIA-04 双轨口径同 history.rs）。
pub async fn fetch_history_for_stats(
    client: &MediaClient,
) -> Result<Vec<PlaybackRecordDto>, MediaError> {
    // 服务端 clamp 1..500（MEDIA-42）；常量 200 在窗内，仍显式收敛防服务端口径漂移。
    let limit = STATS_HISTORY_LIMIT.clamp(1, 500);
    let n_str = limit.to_string();
    let refs: Vec<(&str, &str)> = vec![("limit", n_str.as_str())];
    client
        .get_query("/api/playback/history", &refs, Queue::Background)
        .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::items::MediaItemRow;
    use crate::db::run_migrations;

    async fn pool() -> SqlitePool {
        let pool = crate::db::connect("sqlite::memory:").await.unwrap();
        run_migrations(&pool).await.unwrap();
        pool
    }

    fn item(
        id: &str,
        title: Option<&str>,
        title_raw: Option<&str>,
        key: Option<&str>,
    ) -> MediaItemDto {
        MediaItemDto {
            id: id.to_string(),
            title: title.map(str::to_string),
            title_raw: title_raw.map(str::to_string),
            object_key: key.map(str::to_string),
            category_id: Some("c1".into()),
            library_id: Some("lib-1".into()),
            file_size: Some(1),
            duration: Some(60),
            width: None,
            height: None,
            format: None,
            cover_thumb_id: None,
            rating: Some(1),
        }
    }

    fn row(id: &str, title: &str, category_id: Option<&str>) -> MediaItemRow {
        MediaItemRow {
            id: id.into(),
            title: title.into(),
            title_raw: Some(format!("{title}.mkv")),
            object_key: Some(format!("media/{id}.mkv")),
            category_id: category_id.map(str::to_string),
            library_id: Some("lib-1".into()),
            file_size: Some(1),
            duration: Some(60),
            width: None,
            height: None,
            format: None,
            cover_thumb_id: None,
            watched: false,
            last_position: 0,
            rating: Some(1),
            deleted: false,
        }
    }

    fn rec(item_id: &str, pos: i64, at: Option<&str>) -> PlaybackRecordDto {
        PlaybackRecordDto {
            id: None,
            item_id: item_id.into(),
            position_seconds: Some(pos),
            duration_seconds: Some(100),
            last_played_at: at.map(str::to_string),
        }
    }

    /// split_keywords：多空白/全空白/中英混排小写化。
    #[test]
    fn split_keywords_normalizes_tokens() {
        assert_eq!(split_keywords("  Fight   Club "), vec!["fight", "club"]);
        assert!(split_keywords("   \t ").is_empty(), "全空白=空词元集");
        assert_eq!(split_keywords("搏击Club"), vec!["搏击club"]);
    }

    /// item_matches_keyword：三列各命中 + 大小写 + 未命中 + 空词全量。
    #[test]
    fn item_matches_three_columns_case_insensitive() {
        let by_title = item("m1", Some("Fight Club"), None, None);
        assert!(item_matches_keyword(&by_title, "fight"));
        let by_raw = item("m2", None, Some("SE7.mkv"), None);
        assert!(item_matches_keyword(&by_raw, "se7"));
        let by_key = item("m3", None, None, Some("media/Kaiji.mp4"));
        assert!(item_matches_keyword(&by_key, "kaiji"));
        let miss = item("m4", Some("Alpha"), Some("a.mkv"), Some("media/a.mp4"));
        assert!(!item_matches_keyword(&miss, "zzz"));
        assert!(item_matches_keyword(&miss, ""), "空词=全量命中");
    }

    /// filter_by_keyword：多词 AND、空词全量、空列表。
    #[test]
    fn filter_by_keyword_all_tokens_and_empty_passthrough() {
        let items = vec![
            item("m1", Some("Fight Club 1999"), None, None),
            item("m2", Some("Fight Club"), None, None),
            item("m3", Some("Club"), None, None),
        ];
        let ids: Vec<&str> = filter_by_keyword(&items, "fight club")
            .into_iter()
            .map(|i| i.id.as_str())
            .collect();
        assert_eq!(ids, vec!["m1", "m2"], "两词元均须命中（AND）");
        assert_eq!(filter_by_keyword(&items, "").len(), 3, "空词=全量");
        assert_eq!(filter_by_keyword(&items, "  ").len(), 3, "纯空白=全量");
        assert!(filter_by_keyword(&[], "x").is_empty());
    }

    /// BatchOpSummary 三态文案：全成功 / 部分失败 / 全失败。
    #[test]
    fn batch_summary_line_three_states() {
        let ok = BatchOpSummary::new(3);
        let mut ok = ok;
        ok.record_ok();
        ok.record_ok();
        ok.record_ok();
        assert!(ok.is_all_ok());
        assert_eq!(ok.summary_line(), "3 项全部成功");

        let mut partial = BatchOpSummary::new(3);
        partial.record_ok();
        partial.record_failure("m2", "参数错误: 标题不能为空".into());
        partial.record_ok();
        assert!(!partial.is_all_ok());
        assert_eq!(
            partial.summary_line(),
            "2/3 成功；失败：m2（参数错误: 标题不能为空）"
        );

        let mut all_failed = BatchOpSummary::new(2);
        all_failed.record_failure("m1", "无法连接服务端".into());
        all_failed.record_failure("m2", "请求队列繁忙".into());
        assert_eq!(
            all_failed.summary_line(),
            "0/2 成功；失败：m1（无法连接服务端）；m2（请求队列繁忙）"
        );
    }

    /// 批量归类 None 目标先行拦截（服务端无法表达清空分类；P2 缺口）。
    #[tokio::test]
    async fn batch_assign_rejects_none_target() {
        let pool = pool().await;
        let client = MediaClient::connect("192.168.1.10").await.unwrap();
        let err = batch_assign_category(&client, &pool, &["m1".into()], None)
            .await
            .expect_err("None 目标应被拦截");
        assert!(
            matches!(err, MediaError::Validation(ref m) if m.contains("暂不支持清空分类")),
            "{err:?}"
        );
    }

    /// 批量归类本地段：成功后同调用刷新 category_id（读改回写；不回滚语义）。
    /// 服务端半段走 client（集成回归由 tests/ 级 mockito 覆盖，此处钉本地收敛）。
    #[tokio::test]
    async fn batch_assign_local_refresh_roundtrip() {
        let pool = pool().await;
        db::items::refresh_items(&pool, &[row("m1", "Alpha", Some("c1"))])
            .await
            .unwrap();
        // 直接驱动本地同调用刷新原语（batch_assign_category 成功分支调用点）。
        db::items::set_item_category(&pool, "m1", Some("c9"))
            .await
            .unwrap();
        let read = db::items::get_item(&pool, "m1").await.unwrap().unwrap();
        assert_eq!(read.category_id.as_deref(), Some("c9"));
        // 未缓存 id：本地刷新幂等 0 行不报错（服务端先写、本地未命中的容错）。
        assert!(db::items::set_item_category(&pool, "ghost", Some("c9"))
            .await
            .unwrap()
            .is_none());
    }

    /// aggregate_play_stats：计数、tiebreak、同 item 多条、None 排后、空列表。
    #[test]
    fn aggregate_play_stats_counts_and_orders() {
        let records = vec![
            rec("m1", 10, Some("2026-11-01T10:00:00")),
            rec("m2", 20, Some("2026-11-02T10:00:00")),
            rec("m1", 30, Some("2026-11-03T10:00:00")),
            rec("m3", 5, None),
        ];
        let stats = aggregate_play_stats(&records);
        let ids: Vec<&str> = stats.iter().map(|s| s.media_id.as_str()).collect();
        assert_eq!(ids, vec!["m1", "m2", "m3"], "计数降序；None 排后");
        assert_eq!(stats[0].play_count, 2);
        assert_eq!(stats[0].total_position, 40, "累计位置");
        assert_eq!(
            stats[0].last_played_at.as_deref(),
            Some("2026-11-03T10:00:00")
        );
        assert!(stats[2].last_played_at.is_none());
        // tiebreak：同计数按 last_played_at 字典序降序。
        let tie = vec![
            rec("a", 1, Some("2026-11-01T00:00:00")),
            rec("b", 1, Some("2026-11-09T00:00:00")),
        ];
        let tie_stats = aggregate_play_stats(&tie);
        assert_eq!(tie_stats[0].media_id, "b", "较新播放排前");
        assert!(aggregate_play_stats(&[]).is_empty());
    }

    /// join_stat_titles：命中本地标题 / 缺失回落 media_id。
    #[test]
    fn join_stat_titles_falls_back_to_id() {
        let stats = aggregate_play_stats(&[rec("m1", 9, Some("t"))]);
        let mut titles = HashMap::new();
        titles.insert("m1".to_string(), "搏击俱乐部".to_string());
        let views = join_stat_titles(&stats, &titles);
        assert_eq!(views[0].title, "搏击俱乐部");
        assert_eq!(views[0].play_count, 1);
        // 缺键回落 id。
        let views2 = join_stat_titles(&stats, &HashMap::new());
        assert_eq!(views2[0].title, "m1", "未缓存条目回落 media_id");
    }
}

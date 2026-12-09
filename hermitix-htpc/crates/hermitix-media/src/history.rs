//! history（M3-b 读侧+写侧）：播放记录上报 / 观看历史 / 本地进度双写 / 续播模型。
//!
//! 契约锚点（04 §4.1 media 组 + D-MEDIA-04 域内分页双轨，盘点实测口径）：
//! - MEDIA-41 `POST /api/playback/record`：**双命名 media_id/item_id**（serde alias
//!   同收，服务端 :741-744 双读）；upsert 唯一键 user+item，无 device 维度（§9-6 待裁）；
//! - MEDIA-42 `GET /api/playback/history`：**limit 语义（默认 50）**，数组直出无信封，
//!   **禁按 page/size 解析**（D-MEDIA-04：/api/media=page+size 与 history=limit 双轨）；
//! - 本地双写（2026-11-26 14:26 裁决）：服务端 record 成功 → write_local_progress
//!   同调用刷新本地缓存（media_items.watched/last_position，本地不回滚语义）。

use hermitix_net::Queue;
use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;

use crate::client::{MediaClient, MediaError};
use crate::db;
use crate::library::db_err;

/// MEDIA-42：history 默认 limit（服务端同默认并 clamp 1..500）。
pub const DEFAULT_HISTORY_LIMIT: i64 = 50;

/// MEDIA-41 record 请求体：media_id/item_id 双命名（序列化写 media_id，反序列化经
/// alias 同收 item_id——与服务端双读口径对齐；position/duration 按服务端字段名 snake_case）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlaybackRecordBody {
    #[serde(rename = "media_id", alias = "item_id")]
    pub media_id: String,
    #[serde(default)]
    pub position_seconds: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_seconds: Option<i64>,
}

/// MEDIA-41 record 响应：状态对象 status=ok/media_id。
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct PlaybackRecordAckDto {
    pub status: String,
    pub media_id: String,
}

/// MEDIA-42 history 实体（PlaybackRecord 平铺，数组直出；camelCase 双收口径）。
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaybackRecordDto {
    #[serde(default)]
    pub id: Option<String>,
    /// 条目 id（服务端 itemId；alias 同收 item_id/media_id 两种命名）。
    #[serde(alias = "media_id", alias = "item_id")]
    pub item_id: String,
    #[serde(default, alias = "position_seconds")]
    pub position_seconds: Option<i64>,
    #[serde(default, alias = "duration_seconds")]
    pub duration_seconds: Option<i64>,
    #[serde(default, alias = "last_played_at")]
    pub last_played_at: Option<String>,
}

/// 续播点（本地读模型；服务端真相=playback_progress，本地 watched/last_position 为展示冗余）。
#[derive(Debug, Clone, PartialEq)]
pub struct ResumePoint {
    pub media_id: String,
    pub last_position: i64,
    /// 观看到位标记：position >= 90% duration 派生（旧仓 tv 端口径；服务端无 watched 列）。
    pub watched: bool,
    /// ISO-8601 时间（服务端 lastPlayedAt / 本地 updated_at 归一）。
    pub updated_at: String,
}

impl ResumePoint {
    /// 从服务端观看记录派生续播点（watched 边界：恰达 90% 已算看到位）。
    pub fn from_record(rec: &PlaybackRecordDto) -> Self {
        let watched = match (rec.position_seconds, rec.duration_seconds) {
            (Some(p), Some(d)) if d > 0 => p.saturating_mul(10) >= d.saturating_mul(9),
            _ => false,
        };
        ResumePoint {
            media_id: rec.item_id.clone(),
            last_position: rec.position_seconds.unwrap_or(0),
            watched,
            updated_at: rec.last_played_at.clone().unwrap_or_default(),
        }
    }
}

/// 「继续观看」展示行（library 读侧衔接类型：标题/封面 + 进度列，P5/P8 media 页消费）。
#[derive(Debug, Clone, PartialEq)]
pub struct ResumeEntry {
    pub media_id: String,
    pub title: String,
    pub cover_thumb_id: Option<String>,
    pub last_position: i64,
    pub watched: bool,
}

/// watched 派生纯函数（record 双写与 ResumePoint::from_record 同一口径，集中一处）。
fn is_watched(position_seconds: i64, duration_seconds: Option<i64>) -> bool {
    match duration_seconds {
        Some(d) if d > 0 => position_seconds.saturating_mul(10) >= d.saturating_mul(9),
        _ => false,
    }
}

/// 播放心跳节流间隔（秒）：契约层口径 **15s**（04-接口契约-卷C2:64 / 卷C3:32 /
/// 卷C6:51 + 原型 P8 四处一致「15s 节流 + 暂停/退出终报」）。
/// 终报（退出 / seek 后位置跳变）**不受**本节流限制。
pub const PROGRESS_HEARTBEAT_INTERVAL_SECS: u64 = 15;

/// 进度上报节流判据（纯函数，唯一真相）：
/// - `terminal=true`（退出 / seek 后终报）→ **立即报**（不等节流窗口）；
/// - 心跳：距上次成功上报 ≥ `PROGRESS_HEARTBEAT_INTERVAL_SECS` 才报；
/// - 首次（`last_reported_at=None`）→ 报。
///
/// 判据下沉域层（app/UI 共用一份，禁两处各写阈值）。
pub fn should_report_progress(
    last_reported_at: Option<std::time::Instant>,
    now: std::time::Instant,
    terminal: bool,
) -> bool {
    if terminal {
        return true;
    }
    match last_reported_at {
        None => true,
        Some(last) => now.duration_since(last).as_secs() >= PROGRESS_HEARTBEAT_INTERVAL_SECS,
    }
}

/// MEDIA-41：上报播放位置（upsert user+item）→ 成功后本地进度双写（同调用刷新）。
pub async fn record_playback(
    client: &MediaClient,
    pool: &SqlitePool,
    media_id: &str,
    position_seconds: i64,
    duration_seconds: Option<i64>,
) -> Result<PlaybackRecordAckDto, MediaError> {
    let body = PlaybackRecordBody {
        media_id: media_id.to_string(),
        position_seconds,
        duration_seconds,
    };
    // 队列=Heartbeat（契约 04-接口契约-卷C5:77 明列「播放心跳」走 Heartbeat 队列；
    // Interactive 是用户交互队列，心跳入 Interactive 会抢占交互配额）。
    let ack = client
        .post_json("/api/playback/record", &body, Queue::Heartbeat)
        .await?;
    // 本地双写：服务端先写成功 → 本地缓存同调用刷新（不回滚语义）。
    let watched = is_watched(position_seconds, duration_seconds);
    db::items::write_local_progress(pool, media_id, watched, position_seconds)
        .await
        .map_err(db_err)?;
    Ok(ack)
}

/// ⑯轮（Q-P11）：播放进度上报**结果**（服务端优先；失败 → 本地留存待补报）。
#[derive(Debug, Clone, PartialEq)]
pub enum PlaybackOutcome {
    /// 服务端已接收（ack 原样透传）。
    Reported { ack: PlaybackRecordAckDto },
    /// 服务端不可达 → **已本地双写 + 入补报队列**（进度**不丢**，待重放器补报）。
    QueuedLocally { error: String },
}

/// ⑯轮（Q-P11）：上报播放进度，**失败不丢进度**。
///
/// 流程：
/// 1. 先调 `record_playback`（**服务端优先**，语义不变）→ 成功即 `Reported`；
/// 2. 失败 → **本地双写**（`write_local_progress`，与成功路径同写）→ **入补报队列**
///    （`media_playback_outbox`，**独立表**；禁复用 `sync_outbox`——服务端未注册该实体）
///    → 返回 `QueuedLocally`（**禁**再抛 Err 让 app 静默丢进度）。
///
/// 既有 `record_playback` **不改**（纯上报语义保持不变）。
pub async fn record_playback_or_queue(
    client: &MediaClient,
    pool: &SqlitePool,
    media_id: &str,
    position_seconds: i64,
    duration_seconds: Option<i64>,
) -> Result<PlaybackOutcome, MediaError> {
    match record_playback(client, pool, media_id, position_seconds, duration_seconds).await {
        Ok(ack) => Ok(PlaybackOutcome::Reported { ack }),
        Err(error) => {
            let message = error.user_message();
            // 本地双写（与成功路径同写）：服务端不可达时**进度仍留本地**。
            let watched = is_watched(position_seconds, duration_seconds);
            db::items::write_local_progress(pool, media_id, watched, position_seconds)
                .await
                .map_err(db_err)?;
            // 入补报队列（独立表；同 media_id 覆盖为最新位置）。
            db::playback_outbox::enqueue_playback(
                pool,
                media_id,
                position_seconds,
                duration_seconds,
                &message,
            )
            .await
            .map_err(db_err)?;
            Ok(PlaybackOutcome::QueuedLocally { error: message })
        }
    }
}

/// ⑯轮（Q-P40）：补报重放统计（纯数据）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PendingPlaybackStats {
    /// 本批扫描到的待补报条数。
    pub scanned: usize,
    /// 补报成功并已删除本地行的条数。
    pub succeeded: usize,
    /// 补报失败（行保留、attempts+1）的条数。
    pub failed: usize,
}

/// ⑯轮（Q-P40）：**补报重放**——把本地待补报的进度重新打到服务端。
///
/// 逐条：
/// - 成功 → `delete_playback`（进度已到服务端 → 本地待补报副本无意义）；
/// - 失败 → `mark_playback_attempt`（attempts+1，**行保留**待下次重试）+ **失败即止**
///   （本批停：网络大概率仍不通，禁连续超时拖慢心跳）；
/// - DB 故障 → `Err`（显式失败）。
///
/// 约束：`limit ≤ 0` → **不动表**（禁无限取全表）；单批上限由调用方给（禁无界重放）。
pub async fn replay_pending_playback(
    client: &MediaClient,
    pool: &SqlitePool,
    limit: i64,
) -> Result<PendingPlaybackStats, MediaError> {
    let mut stats = PendingPlaybackStats::default();
    if limit <= 0 {
        return Ok(stats);
    }
    let rows = db::playback_outbox::list_pending_playback(pool, limit)
        .await
        .map_err(db_err)?;
    stats.scanned = rows.len();
    for row in rows {
        match record_playback(
            client,
            pool,
            &row.media_id,
            row.position_seconds,
            row.duration_seconds,
        )
        .await
        {
            Ok(_) => {
                db::playback_outbox::delete_playback(pool, &row.media_id)
                    .await
                    .map_err(db_err)?;
                stats.succeeded += 1;
            }
            Err(error) => {
                db::playback_outbox::mark_playback_attempt(
                    pool,
                    &row.media_id,
                    &error.user_message(),
                )
                .await
                .map_err(db_err)?;
                stats.failed += 1;
                // 失败即止（网络大概率仍不通；禁连续超时拖慢心跳）。
                break;
            }
        }
    }
    Ok(stats)
}

/// MEDIA-42：观看历史（limit 默认 50；数组直出——禁按 page/size 解析，D-MEDIA-04 双轨）。
pub async fn fetch_history(
    client: &MediaClient,
    limit: Option<i64>,
) -> Result<Vec<PlaybackRecordDto>, MediaError> {
    let n = limit.unwrap_or(DEFAULT_HISTORY_LIMIT).max(1);
    let n_str = n.to_string();
    let refs: Vec<(&str, &str)> = vec![("limit", n_str.as_str())];
    client
        .get_query("/api/playback/history", &refs, Queue::Interactive)
        .await
}

/// 本地「继续观看」行：get_item 读进度列（deleted 排除；缓存未命中=None）。
pub async fn local_resume_entry(
    pool: &SqlitePool,
    media_id: &str,
) -> Result<Option<ResumeEntry>, MediaError> {
    let row = db::items::get_item(pool, media_id).await.map_err(db_err)?;
    Ok(row.filter(|r| !r.deleted).map(|r| ResumeEntry {
        media_id: r.id,
        title: r.title,
        cover_thumb_id: r.cover_thumb_id,
        last_position: r.last_position,
        watched: r.watched,
    }))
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

    fn sample_row(id: &str, title: &str, watched: bool, pos: i64, deleted: bool) -> MediaItemRow {
        MediaItemRow {
            id: id.into(),
            title: title.into(),
            title_raw: Some(format!("{title}.mkv")),
            object_key: Some(format!("media/{id}.mkv")),
            category_id: Some("c1".into()),
            library_id: Some("lib-1".into()),
            file_size: Some(2048),
            duration: Some(900),
            width: Some(1920),
            height: Some(1080),
            format: Some("mkv".into()),
            cover_thumb_id: Some(format!("thumb-{id}")),
            watched,
            last_position: pos,
            rating: Some(1),
            deleted,
        }
    }

    /// 进度上报节流判据（纯函数，正例 + 反例）：
    /// 正例=首次上报 / 距上次 ≥15s / 终报；反例=距上次 <15s 的心跳。
    #[test]
    fn progress_throttle_allows_heartbeat_only_after_interval() {
        let now = std::time::Instant::now();
        // 正例①：首次 → 报。
        assert!(should_report_progress(None, now, false), "首次应上报");
        // 反例：刚报过（0s）→ 心跳不报。
        assert!(
            !should_report_progress(Some(now), now, false),
            "距上次 <15s 的心跳不应上报"
        );
        // 反例：14s → 仍不报（边界内）。
        let last = now - std::time::Duration::from_secs(14);
        assert!(
            !should_report_progress(Some(last), now, false),
            "14s 未达 15s 阈值不应上报"
        );
        // 正例②：15s → 报（边界）。
        let last = now - std::time::Duration::from_secs(15);
        assert!(
            should_report_progress(Some(last), now, false),
            "15s 达阈值应上报"
        );
        // 正例③：终报 → 立即报（不受节流限制）。
        assert!(
            should_report_progress(Some(now), now, true),
            "终报（退出/seek 后）应立即上报"
        );
    }

    /// record body serde：序列化写 media_id；反序列化同收 item_id（双命名）。
    #[tokio::test]
    async fn record_body_dual_naming_roundtrip() {
        let body = PlaybackRecordBody {
            media_id: "m1".into(),
            position_seconds: 90,
            duration_seconds: Some(600),
        };
        let json = serde_json::to_value(&body).unwrap();
        assert_eq!(
            json,
            serde_json::json!({"media_id": "m1", "position_seconds": 90, "duration_seconds": 600}),
            "序列化按服务端主命名 media_id"
        );
        // item_id 键应可解析（服务端双读兼容）。
        let by_item: PlaybackRecordBody =
            serde_json::from_str(r#"{"item_id":"m2","position_seconds":30}"#).unwrap();
        assert_eq!(by_item.media_id, "m2");
        assert_eq!(by_item.position_seconds, 30);
        assert_eq!(by_item.duration_seconds, None, "duration 可省");
        let back: PlaybackRecordBody =
            serde_json::from_str(&serde_json::to_string(&body).unwrap()).unwrap();
        assert_eq!(back, body, "序列化→反序列化往返一致");
    }

    /// history DTO serde：数组直出形态（无 page/size/total 包裹）。
    #[tokio::test]
    async fn history_dto_is_flat_array() {
        let raw = r#"[{"id":"r1","userId":"u1","itemId":"m1","positionSeconds":900,
        "durationSeconds":1000,"lastPlayedAt":"2026-11-28T17:41:00.123"},
        {"id":"r2","userId":"u1","itemId":"m2","positionSeconds":30,"durationSeconds":null,
        "lastPlayedAt":"2026-11-27T10:00:00"}]"#;
        let recs: Vec<PlaybackRecordDto> = serde_json::from_str(raw).expect("数组应可解析");
        assert_eq!(recs.len(), 2);
        assert_eq!(recs[0].item_id, "m1");
        assert_eq!(recs[0].position_seconds, Some(900));
        assert_eq!(recs[0].duration_seconds, Some(1000));
        assert_eq!(
            recs[0].last_played_at.as_deref(),
            Some("2026-11-28T17:41:00.123")
        );
        assert_eq!(recs[1].duration_seconds, None);
        // 双轨禁混：page/size 信封形态不是 history 形态（解析必须失败，D-MEDIA-04）。
        assert!(
            serde_json::from_str::<Vec<PlaybackRecordDto>>(r#"{"page":1,"size":50,"items":[]}"#)
                .is_err(),
            "history 禁按 page/size 解析"
        );
        // snake_case 实体同样双收。
        let snake: Vec<PlaybackRecordDto> = serde_json::from_str(
            r#"[{"item_id":"m3","position_seconds":5,"last_played_at":"2026-11-01T00:00:00"}]"#,
        )
        .unwrap();
        assert_eq!(snake[0].item_id, "m3");
        assert_eq!(snake[0].position_seconds, Some(5));
    }

    /// record ack serde（status=ok/media_id）。
    #[tokio::test]
    async fn record_ack_serde() {
        let ack: PlaybackRecordAckDto =
            serde_json::from_str(r#"{"status":"ok","media_id":"m1"}"#).unwrap();
        assert_eq!(ack.status, "ok");
        assert_eq!(ack.media_id, "m1");
    }

    /// ResumePoint::from_record：watched 派生边界（90% 到位 / 89% 未到位 / 无时长不派生）。
    #[tokio::test]
    async fn resume_point_from_record_boundaries() {
        let rec = |pos: Option<i64>, dur: Option<i64>, ts: &str| PlaybackRecordDto {
            id: Some("r1".into()),
            item_id: "m1".into(),
            position_seconds: pos,
            duration_seconds: dur,
            last_played_at: Some(ts.into()),
        };
        let at_90 = ResumePoint::from_record(&rec(Some(900), Some(1000), "t1"));
        assert!(at_90.watched, "恰达 90% 算看到位");
        assert_eq!(at_90.last_position, 900);
        assert_eq!(at_90.updated_at, "t1");
        let below = ResumePoint::from_record(&rec(Some(890), Some(1000), "t2"));
        assert!(!below.watched);
        let no_dur = ResumePoint::from_record(&rec(Some(890), None, "t3"));
        assert!(!no_dur.watched, "无时长信息不派生 watched");
        let null_pos = ResumePoint::from_record(&rec(None, Some(1000), ""));
        assert_eq!(null_pos.last_position, 0);
        // record_playback 双写与 from_record 同一 is_watched 口径（汇合点断言）。
        assert_eq!(is_watched(900, Some(1000)), at_90.watched);
    }

    /// 本地进度双写往返：write_local_progress → get_item 回读 watched/last_position。
    #[tokio::test]
    async fn local_progress_write_roundtrip() {
        let pool = pool().await;
        db::items::refresh_items(&pool, &[sample_row("m1", "Alpha", false, 0, false)])
            .await
            .unwrap();
        // 双写本地半段（服务端半段走 client，mockito 回归由集成层补）。
        db::items::write_local_progress(&pool, "m1", true, 4210)
            .await
            .unwrap();
        let row = db::items::get_item(&pool, "m1").await.unwrap().unwrap();
        assert!(row.watched);
        assert_eq!(row.last_position, 4210);
        // 缓存未命中的 id：影响 0 行不报错（record 先于首次同步的容错）。
        assert_eq!(
            db::items::write_local_progress(&pool, "ghost", true, 10)
                .await
                .unwrap(),
            0
        );
    }

    /// 本地「继续观看」行：进度列读回；deleted 排除；未命中 None。
    #[tokio::test]
    async fn local_resume_entry_readback() {
        let pool = pool().await;
        db::items::refresh_items(
            &pool,
            &[
                sample_row("m1", "Alpha", true, 4210, false),
                sample_row("m2", "Gone", true, 99, true),
            ],
        )
        .await
        .unwrap();
        let entry = local_resume_entry(&pool, "m1")
            .await
            .unwrap()
            .expect("应读到");
        assert_eq!(entry.media_id, "m1");
        assert_eq!(entry.title, "Alpha");
        assert_eq!(entry.cover_thumb_id.as_deref(), Some("thumb-m1"));
        assert_eq!(entry.last_position, 4210);
        assert!(entry.watched);
        assert!(
            local_resume_entry(&pool, "m2").await.unwrap().is_none(),
            "deleted 排除"
        );
        assert!(local_resume_entry(&pool, "nope").await.unwrap().is_none());
    }
}

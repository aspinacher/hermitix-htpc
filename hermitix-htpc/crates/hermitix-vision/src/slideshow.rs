//! slideshow（M4-c，vision-lib-worker 施工）：幻灯片放映=沉浸放映+歌词式解说+配置抽屉。
//! 页面 vision.slideshow｜功能点 VIS-16（M3 出口项，Q7 已终签）｜COM-14 屏保复用（只读子集）。
//! 契约锚点：captions 端点服务端缺失（T-VIS-05，04 §1.5 已显式接受兜底）——解说文本由
//! photo 详情的 description/annotations 拼接；范围六入口+范围快照确认；配置 10 项写回 config。
//! 放映状态机为纯本地编排（无服务端端点）；断连降级由调用方经 VisionError 归一处理。
//!
//! 【施工展开口径】
//! - **纯本地编排**：盘点 45 路由无 slideshow/captions 半点（planned 8 端点归服务端
//!   后续排期）——本模块零服务端调用、零端点臆造；断连/降级由调用方经 VisionError
//!   归一处理，本模块不自行重试。
//! - 放映状态机：播放/暂停/上一张/下一张/停止 + 进度计时（tick 累加，满 interval 自动
//!   前进）；循环边界（loop_on：末页 wrap / 停驻末张转 Stopped）。
//! - 解说兜底：captions 端点缺失（T-VIS-05，04 §1.5 显式接受兜底）→ 文本 = photo 详情的
//!   description/annotations 拼接（服务端详情实证无 description 字段，本地 photos 行
//!   description 列 + annotations 全文双源）；展示受 captions_on 开关门控。
//! - 范围=六入口 + 范围快照确认（snapshot_slides 范围确定后冻结 id/解说/拍摄时间，
//!   防放映中被服务端变更影响；本地 miss 的 id 跳过不回源——纯本地口径）。
//! - 配置抽屉 10 项写回 config：本模块只提供结构化序列化/校验（JSON 字符串 ↔
//!   SlideshowConfig + sanitize 收敛），**落盘由调用方经既有本地配置存储承接**
//!   （hermitix-settings 归 app 层；vision crate 不加该依赖，R2 白名单冻结）；
//!   调用方按 config 口径参照 media player.rs 的本地配置处理范式。
//! - COM-14 屏保复用（只读子集）：screensaver_view 暴 exposé 只读放映状态
//!   （当前张/进度/状态），播放控制（play/pause/next/prev/stop）不暴露给屏保。

use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;

use crate::client::VisionError;
use crate::db;
use crate::viewer;

/// sqlx 错误 → VisionError（DB 层失败归一 Internal，透传原文供排障；media 范本同口径）。
pub fn db_err(e: sqlx::Error) -> VisionError {
    VisionError::Internal(e.to_string())
}

/// 每张停留默认秒数（配置项 1/10）。
pub const DEFAULT_INTERVAL_SECS: u32 = 5;

/// 停留秒数下限（clamp 1..600）。
pub const MIN_INTERVAL_SECS: u32 = 1;

/// 停留秒数上限。
pub const MAX_INTERVAL_SECS: u32 = 600;

/// 切换动画默认时长 ms（配置项 4/10）。
pub const DEFAULT_TRANSITION_MS: u32 = 600;

/// 切换动画时长上限 ms。
pub const MAX_TRANSITION_MS: u32 = 5_000;

/// 播放顺序（配置项 2/10）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PlayOrder {
    /// 顺序播放。
    Sequential,
    /// 乱序播放（shuffleSeed 决定置换表；同种子同次序，可复现）。
    Shuffle,
}

/// 切换动画（配置项 3/10）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Transition {
    None,
    Fade,
    Slide,
}

/// 幻灯片配置（配置抽屉 10 项；本地配置存储结构化口径）。
/// 序列化 JSON 字符串由调用方经既有本地配置存储承接（vision 不加 settings 依赖，R2 冻结）；
/// 双轨口径同域 DTO 家族（camelCase + snake alias 由 serde rename_all 统一）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SlideshowConfig {
    /// 项 1：每张停留秒数（clamp 1..600）。
    pub interval_secs: u32,
    /// 项 2：播放顺序。
    pub order: PlayOrder,
    /// 项 3：切换动画。
    pub transition: Transition,
    /// 项 4：切换动画时长 ms（clamp 0..5000）。
    pub transition_ms: u32,
    /// 项 5：循环播放。
    pub loop_on: bool,
    /// 项 6：解说开关（captions 兜底文本展示门控）。
    pub captions_on: bool,
    /// 项 7：乱序种子（order=shuffle 时置换表种子）。
    pub shuffle_seed: u64,
    /// 项 8：退出放映前确认。
    pub exit_confirm: bool,
    /// 项 9：进度条显示。
    pub progress_visible: bool,
    /// 项 10：开始放映前范围快照确认。
    pub confirm_range: bool,
}

impl Default for SlideshowConfig {
    fn default() -> Self {
        SlideshowConfig {
            interval_secs: DEFAULT_INTERVAL_SECS,
            order: PlayOrder::Sequential,
            transition: Transition::Fade,
            transition_ms: DEFAULT_TRANSITION_MS,
            loop_on: true,
            captions_on: true,
            shuffle_seed: 0,
            exit_confirm: false,
            progress_visible: true,
            confirm_range: false,
        }
    }
}

impl SlideshowConfig {
    /// 收敛越界值（配置读入/抽屉写回均过此函数；纯函数可测）。
    /// interval/transition_ms 数值钳制；枚举/布尔经 serde 强类型不容错。
    pub fn sanitize(&self) -> Self {
        SlideshowConfig {
            interval_secs: self
                .interval_secs
                .clamp(MIN_INTERVAL_SECS, MAX_INTERVAL_SECS),
            transition_ms: self.transition_ms.min(MAX_TRANSITION_MS),
            ..self.clone()
        }
    }

    /// 配置 JSON 写回（调用方落本地 config 存储；读入用 from_config_json）。
    pub fn to_config_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_else(|_| "{}".to_string())
    }

    /// 配置 JSON 读入 + 收敛（坏 JSON → Internal「放映配置解析失败」）。
    pub fn from_config_json(s: &str) -> Result<Self, VisionError> {
        let cfg: SlideshowConfig = serde_json::from_str(s)
            .map_err(|e| VisionError::Internal(format!("放映配置解析失败: {e}")))?;
        Ok(cfg.sanitize())
    }

    /// 每张停留毫秒（tick 判定分母；sanitize 后恒 >0）。
    pub fn interval_ms(&self) -> u64 {
        self.interval_secs as u64 * 1000
    }
}

/// 放映状态（COM-14 屏保只读视图同源暴 exposé）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlideshowState {
    Stopped,
    Playing,
    Paused,
}

/// 单张幻灯片（范围快照条目；冻结防放映中被服务端变更影响）。
#[derive(Debug, Clone, PartialEq)]
pub struct Slide {
    pub photo_id: String,
    /// 解说兜底文本（captions 端点缺失 T-VIS-05；description/annotations 拼接，
    /// 展示受 config.captions_on 门控）。
    pub caption: Option<String>,
    pub taken_at: Option<String>,
}

/// 放映会话（纯本地编排：无任何服务端端点，纪律见模块头）。
pub struct SlideshowSession {
    slides: Vec<Slide>,
    /// 播放次序（order=shuffle 时为种子置换；否则单位置换）。
    order: Vec<usize>,
    /// 当前 order 位置（非 slides 下标）。
    pos: usize,
    state: SlideshowState,
    config: SlideshowConfig,
    /// 当前张已放映毫秒（进度计时；tick 累加）。
    elapsed_ms: u64,
}

impl SlideshowSession {
    /// 新建（范围快照 slides + 配置；order 按配置生成，配置过 sanitize）。
    pub fn new(slides: Vec<Slide>, config: SlideshowConfig) -> Self {
        let order = build_order(slides.len(), config.order, config.shuffle_seed);
        SlideshowSession {
            slides,
            order,
            pos: 0,
            state: SlideshowState::Stopped,
            elapsed_ms: 0,
            config: config.sanitize(),
        }
    }

    pub fn state(&self) -> SlideshowState {
        self.state
    }

    pub fn config(&self) -> &SlideshowConfig {
        &self.config
    }

    /// 快照总数。
    pub fn total(&self) -> usize {
        self.slides.len()
    }

    /// 当前 order 位置（COM-14 屏保/进度条索引）。
    pub fn index(&self) -> usize {
        self.pos
    }

    pub fn elapsed_ms(&self) -> u64 {
        self.elapsed_ms
    }

    /// 当前张（Stopped 未播放时=首张；空快照 → None）。
    pub fn current(&self) -> Option<&Slide> {
        self.order.get(self.pos).map(|&i| &self.slides[i])
    }

    /// 进度比 0..1（进度条消费；interval sanitize 后分母恒 >0）。
    pub fn progress(&self) -> f32 {
        let total_ms = self.config.interval_ms();
        if total_ms == 0 {
            return 1.0;
        }
        (self.elapsed_ms as f32 / total_ms as f32).min(1.0)
    }

    /// 当前张解说（captions_on 关门即不展示；兜底文本快照期已拼好）。
    pub fn slide_caption(&self) -> Option<&str> {
        if !self.config.captions_on {
            return None;
        }
        self.current()?.caption.as_deref()
    }

    /// 播放（空快照 → Validation「放映范围为空」）。
    pub fn play(&mut self) -> Result<(), VisionError> {
        if self.order.is_empty() {
            return Err(VisionError::Validation(
                "放映范围快照为空：无可用照片（六入口均未命中本地缓存）".into(),
            ));
        }
        self.state = SlideshowState::Playing;
        Ok(())
    }

    /// 暂停（仅 Playing → Paused）。
    pub fn pause(&mut self) {
        if self.state == SlideshowState::Playing {
            self.state = SlideshowState::Paused;
        }
    }

    /// 播放/暂停切换（COM-14 屏保只读视图不调本方法）。
    pub fn toggle(&mut self) -> Result<(), VisionError> {
        if self.state == SlideshowState::Playing {
            self.pause();
            Ok(())
        } else {
            self.play()
        }
    }

    /// 停止（回首张、清零计时；不销毁快照）。
    pub fn stop(&mut self) {
        self.state = SlideshowState::Stopped;
        self.pos = 0;
        self.elapsed_ms = 0;
    }

    /// 下一张（loop_on 边界：末张后 wrap / 停驻末张转 Stopped；返回是否前进）。
    /// 命名避开 Iterator::next（clippy::should_implement_trait——放映语义非迭代器）。
    pub fn next_slide(&mut self) -> bool {
        self.advance(1)
    }

    /// 上一张（首张前：loop_on wrap 到末张 / 停驻首张；返回是否后退）。
    pub fn prev_slide(&mut self) -> bool {
        self.advance(-1)
    }

    /// 跳转指定 slides 下标（转 order 位置；空快照/越界 → Validation）。
    pub fn jump(&mut self, slide_index: usize) -> Result<(), VisionError> {
        if self.order.is_empty() {
            return Err(VisionError::Validation(
                "放映范围快照为空：无可用照片".into(),
            ));
        }
        let Some(pos) = self.order.iter().position(|&i| i == slide_index) else {
            return Err(VisionError::Validation(format!(
                "跳转下标越界：{slide_index}（快照共 {} 张）",
                self.slides.len()
            )));
        };
        self.pos = pos;
        self.elapsed_ms = 0;
        Ok(())
    }

    /// 放映计时推进（delta_ms；仅 Playing 态累加）：
    /// 满 interval → 自动下一张（末张按 loop_on wrap 或停驻末张转 Stopped）。
    /// 返回本 tick 是否发生了翻页。
    /// D24：elapsed_ms saturating_add（系统休眠/时钟跳变后单票超大 delta_ms 可达
    /// u64 溢出域，debug 下溢出即 panic——计时累加是每条 tick 的必经路径）。
    pub fn tick(&mut self, delta_ms: u64) -> bool {
        if self.state != SlideshowState::Playing || self.order.is_empty() {
            return false;
        }
        self.elapsed_ms = self.elapsed_ms.saturating_add(delta_ms);
        if self.elapsed_ms >= self.config.interval_ms() {
            return self.advance(1);
        }
        false
    }

    /// COM-14 屏保复用（只读子集）：暴 exposé 只读放映状态不做控制——
    /// 屏保渲染消费本结构；播放控制仍归放映器本体。
    pub fn screensaver_view(&self) -> ScreensaverView {
        ScreensaverView {
            photo_id: self.current().map(|s| s.photo_id.clone()),
            caption: self.slide_caption().map(str::to_string),
            index: self.pos,
            total: self.slides.len(),
            state: self.state,
            progress: self.progress(),
        }
    }

    /// 次序推进内核（delta=+1/-1；越界按 loop_on wrap 或边界停驻）。
    fn advance(&mut self, delta: i64) -> bool {
        if self.order.is_empty() {
            return false;
        }
        let n = self.order.len() as i64;
        let target = self.pos as i64 + delta;
        let (new_pos, moved) = if (0..n).contains(&target) {
            (target as usize, true)
        } else if self.config.loop_on {
            ((((target % n) + n) % n) as usize, true)
        } else if target >= n {
            // 非循环末张播完：停驻末张 + 状态归 Stopped（tick 自动收尾）。
            (n as usize - 1, false)
        } else {
            // 非循环首张 prev：停驻首张，不改状态。
            (0, false)
        };
        if moved {
            self.pos = new_pos;
            self.elapsed_ms = 0;
        } else if target >= n && self.state == SlideshowState::Playing {
            self.state = SlideshowState::Stopped;
        }
        moved
    }
}

/// COM-14 屏保只读视图（放映状态镜像；屏保只读不做控制）。
#[derive(Debug, Clone, PartialEq)]
pub struct ScreensaverView {
    pub photo_id: Option<String>,
    pub caption: Option<String>,
    pub index: usize,
    pub total: usize,
    pub state: SlideshowState,
    /// 当前张进度比 0..1（progress_visible 门控归 UI）。
    pub progress: f32,
}

/// 播放次序表（顺序=单位置换；乱序=种子置换；空快照=空表）。
/// 乱序用 xorshift64* 确定性伪随机（vision 依赖面无 rand；同种子同置换可复现可测）。
pub fn build_order(n: usize, order: PlayOrder, seed: u64) -> Vec<usize> {
    let mut v: Vec<usize> = (0..n).collect();
    if order == PlayOrder::Shuffle && n > 1 {
        let mut state = seed.wrapping_add(0x9E37_79B9_7F4A_7C15).max(1);
        let mut next = || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        for i in (1..n).rev() {
            let j = (next() % (i as u64 + 1)) as usize;
            v.swap(i, j);
        }
    }
    v
}

/// 范围快照（六入口确定范围后冻结；防放映中被服务端变更影响）：
/// 逐 id 读本地 photos 行 + 解说兜底文本拼接；本地 miss/已软删的 id 跳过
/// （纯本地口径，不回源——断连降级由调用方经 VisionError 归一处理）。
pub async fn snapshot_slides(
    pool: &SqlitePool,
    photo_ids: &[String],
) -> Result<Vec<Slide>, VisionError> {
    let mut slides: Vec<Slide> = Vec::with_capacity(photo_ids.len());
    for id in photo_ids {
        let Some(row) = db::photos::get_photo(pool, id).await.map_err(db_err)? else {
            continue;
        };
        if row.deleted {
            continue;
        }
        let caption = compose_caption(pool, &row).await?;
        slides.push(Slide {
            photo_id: row.id,
            caption,
            taken_at: row.taken_at,
        });
    }
    Ok(slides)
}

/// 解说兜底文本拼接（T-VIS-05：captions 端点缺失，04 §1.5 已显式接受兜底）：
/// photos 行 description 列（VIS-16 兜底源）+ annotations 全文（viewer 本地缓存源），
/// 按序换行拼接；两源皆空 → None。
async fn compose_caption(
    pool: &SqlitePool,
    row: &db::photos::PhotoRow,
) -> Result<Option<String>, VisionError> {
    let mut parts: Vec<String> = Vec::new();
    if let Some(d) = row.description.as_ref().filter(|s| !s.trim().is_empty()) {
        parts.push(d.trim().to_string());
    }
    parts.extend(viewer::local_captions(pool, &row.id).await?);
    if parts.is_empty() {
        Ok(None)
    } else {
        Ok(Some(parts.join("\n")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::run_migrations;

    async fn pool() -> SqlitePool {
        let pool = crate::db::connect("sqlite::memory:").await.unwrap();
        run_migrations(&pool).await.unwrap();
        pool
    }

    fn photo_row(id: &str, description: Option<&str>) -> db::photos::PhotoRow {
        db::photos::PhotoRow {
            id: id.to_string(),
            object_key: Some(format!("vision/{id}.jpg")),
            file_size: Some(2048),
            width: Some(1920),
            height: Some(1080),
            format: Some("jpg".to_string()),
            taken_at: Some(format!("2026-11-0{id}#T10:00:00.000Z")),
            thumb_key: Some(format!("thumb-{id}")),
            categories_csv: None,
            anno_count: 1,
            tags_csv: None,
            camera: None,
            lens: None,
            iso: None,
            aperture: None,
            shutter: None,
            gps: None,
            favorite: false,
            album_id: None,
            description: description.map(str::to_string),
            deleted: false,
            deleted_at: None,
            purge_after: None,
        }
    }

    fn slides(n: usize) -> Vec<Slide> {
        (0..n)
            .map(|i| Slide {
                photo_id: format!("p{i}"),
                caption: None,
                taken_at: None,
            })
            .collect()
    }

    /// 配置默认值 + JSON 双轨 roundtrip + 读入收敛（interval/transition_ms 钳制）。
    #[test]
    fn config_defaults_and_serde_roundtrip() {
        let cfg = SlideshowConfig::default();
        assert_eq!(cfg.interval_secs, DEFAULT_INTERVAL_SECS);
        assert_eq!(cfg.interval_ms(), 5_000);
        assert_eq!(cfg.order, PlayOrder::Sequential);
        assert_eq!(cfg.transition, Transition::Fade);
        assert_eq!(cfg.transition_ms, DEFAULT_TRANSITION_MS);
        assert!(cfg.loop_on && cfg.captions_on && cfg.progress_visible);
        assert!(!cfg.exit_confirm && !cfg.confirm_range);
        assert_eq!(cfg.shuffle_seed, 0);
        // 序列化 10 项齐全（camelCase）。
        let v: serde_json::Value = serde_json::from_str(&cfg.to_config_json()).unwrap();
        for k in [
            "intervalSecs",
            "order",
            "transition",
            "transitionMs",
            "loopOn",
            "captionsOn",
            "shuffleSeed",
            "exitConfirm",
            "progressVisible",
            "confirmRange",
        ] {
            assert!(v.get(k).is_some(), "配置项 {k} 应出现在 JSON");
        }
        // roundtrip 守恒；乱序/动画项可改。
        let shuffled = SlideshowConfig {
            order: PlayOrder::Shuffle,
            transition: Transition::Slide,
            shuffle_seed: 42,
            exit_confirm: true,
            ..SlideshowConfig::default()
        };
        assert_eq!(
            SlideshowConfig::from_config_json(&shuffled.to_config_json()).unwrap(),
            shuffled
        );
        // 读入收敛：interval 0/9999 → 1/600；transition_ms 99999 → 5000。
        let clamped =
            SlideshowConfig::from_config_json(r#"{"intervalSecs":0,"transitionMs":99999}"#)
                .unwrap();
        assert_eq!(clamped.interval_secs, MIN_INTERVAL_SECS);
        assert_eq!(clamped.transition_ms, MAX_TRANSITION_MS);
        // 坏 JSON → Internal（不 panic）。
        assert!(matches!(
            SlideshowConfig::from_config_json("not-json"),
            Err(VisionError::Internal(_))
        ));
    }

    /// 放映状态机基本链：播放/暂停/下一张/上一张/停止（非循环）。
    #[test]
    fn session_play_pause_next_prev_stop() {
        let mut s = SlideshowSession::new(slides(3), SlideshowConfig::default());
        assert_eq!(s.state(), SlideshowState::Stopped);
        assert!(s.play().is_ok());
        assert_eq!(s.state(), SlideshowState::Playing);
        s.pause();
        assert_eq!(s.state(), SlideshowState::Paused);
        // toggle 恢复。
        s.toggle().unwrap();
        assert_eq!(s.state(), SlideshowState::Playing);
        // 下一张/上一张 + 当前张跟随。
        assert!(s.next_slide());
        assert_eq!(s.current().unwrap().photo_id, "p1");
        assert!(s.prev_slide());
        assert_eq!(s.current().unwrap().photo_id, "p0");
        // 默认配置 loop_on=true：首张 prev wrap 到末张（循环口径）。
        assert!(s.prev_slide());
        assert_eq!(s.current().unwrap().photo_id, "p2");
        assert_eq!(s.state(), SlideshowState::Playing);
        // 停止回首张。
        s.next_slide();
        s.stop();
        assert_eq!(s.state(), SlideshowState::Stopped);
        assert_eq!(s.current().unwrap().photo_id, "p0");
        assert_eq!(s.elapsed_ms(), 0);
        // 空快照：play 报 Validation，tick/advance 安全返回。
        let mut empty = SlideshowSession::new(Vec::new(), SlideshowConfig::default());
        assert!(matches!(empty.play(), Err(VisionError::Validation(_))));
        assert!(empty.current().is_none());
        assert!(!empty.tick(10_000));
    }

    /// 循环边界：末张 next wrap 回首张；首张 prev wrap 到末张；非循环末张播完
    /// 经 tick 自动收尾为 Stopped。
    #[test]
    fn session_loop_boundaries() {
        let mut s = SlideshowSession::new(
            slides(2),
            SlideshowConfig {
                loop_on: true,
                ..Default::default()
            },
        );
        s.play().unwrap();
        s.next_slide();
        assert_eq!(s.current().unwrap().photo_id, "p1");
        assert!(s.next_slide(), "循环末张再下一张 wrap");
        assert_eq!(s.current().unwrap().photo_id, "p0");
        assert!(s.prev_slide(), "循环首张再上一张 wrap 到末张");
        assert_eq!(s.current().unwrap().photo_id, "p1");
        // 非循环：末张播满 interval → Stopped。
        let mut seq = SlideshowSession::new(
            slides(2),
            SlideshowConfig {
                loop_on: false,
                ..Default::default()
            },
        );
        seq.play().unwrap();
        seq.next_slide();
        assert_eq!(seq.current().unwrap().photo_id, "p1");
        assert!(!seq.tick(4_999));
        assert!(!seq.tick(1), "末张满时：不翻页、停驻末张并收尾为 Stopped");
        assert_eq!(seq.state(), SlideshowState::Stopped);
        assert_eq!(seq.current().unwrap().photo_id, "p1", "停驻末张");
    }

    /// tick 计时：仅 Playing 累加；未满 interval 不翻页；暂停不累加。
    #[test]
    fn tick_auto_advances_and_respects_pause() {
        let mut s = SlideshowSession::new(slides(3), SlideshowConfig::default());
        s.play().unwrap();
        assert!(!s.tick(2_000));
        assert_eq!(s.elapsed_ms(), 2_000);
        assert!((s.progress() - 0.4).abs() < f32::EPSILON);
        assert!(!s.tick(2_999));
        assert!(s.tick(1), "累计 5000ms 满一个 interval");
        assert_eq!(s.current().unwrap().photo_id, "p1");
        assert_eq!(s.elapsed_ms(), 0, "翻页后计时清零");
        s.pause();
        assert!(!s.tick(1_000), "暂停态不吃 tick");
        assert_eq!(s.elapsed_ms(), 0);
        // D24：超大 delta（休眠/时钟跳变）饱和不溢出，满 interval 正常翻页。
        s.toggle().unwrap();
        assert!(s.tick(u64::MAX), "饱和到 u64::MAX 仍满 interval 翻页");
        assert_eq!(s.elapsed_ms(), 0, "翻页后清零");
    }

    /// 播放次序：顺序=单位置换；乱序=确定性置换（同种子同结果、全集不丢重）。
    #[test]
    fn build_order_sequential_and_shuffle_is_permutation() {
        assert_eq!(build_order(4, PlayOrder::Sequential, 7), vec![0, 1, 2, 3]);
        assert!(build_order(0, PlayOrder::Shuffle, 1).is_empty());
        let a = build_order(10, PlayOrder::Shuffle, 42);
        let b = build_order(10, PlayOrder::Shuffle, 42);
        assert_eq!(a, b, "同种子确定性");
        let c = build_order(10, PlayOrder::Shuffle, 43);
        assert_ne!(a, c, "不同种子次序不同（碰撞概略可忽略）");
        let mut sorted = a.clone();
        sorted.sort_unstable();
        assert_eq!(sorted, (0..10).collect::<Vec<_>>(), "置换不丢不重");
    }

    /// 范围快照：冻结 id/解说/拍摄时间；本地 miss/软删跳过；解说双源拼接
    /// （description 列 + annotations 全文）。
    #[tokio::test]
    async fn snapshot_slides_freezes_range_and_composes_caption() {
        let pool = pool().await;
        let mut gone = photo_row("p2", Some("应被跳过"));
        gone.deleted = true;
        db::photos::upsert_photos(
            &pool,
            &[
                photo_row("p1", Some("海边落日")),
                gone,
                photo_row("p3", None),
            ],
        )
        .await
        .unwrap();
        // p1 挂两条批注（解说兜底源）。
        let payload = |b: &str| {
            serde_json::json!({"body": b, "regionX": 0.0, "regionY": 0.0, "regionW": 1.0, "regionH": 1.0})
                .to_string()
        };
        db::annotations::insert_annotation(&pool, "a1", "p1", "text", &payload("标注解说"))
            .await
            .unwrap();
        db::annotations::insert_annotation(&pool, "a2", "p1", "text", &payload("补充一句"))
            .await
            .unwrap();
        let snapshot = snapshot_slides(
            &pool,
            &[
                "p1".to_string(),
                "p2".to_string(),    // 已软删 → 跳过
                "ghost".to_string(), // 本地 miss → 跳过
                "p3".to_string(),
            ],
        )
        .await
        .unwrap();
        assert_eq!(snapshot.len(), 2, "软删/幽灵 id 不入快照");
        assert_eq!(snapshot[0].photo_id, "p1");
        assert_eq!(
            snapshot[0].caption.as_deref(),
            Some("海边落日\n标注解说\n补充一句")
        );
        assert_eq!(snapshot[1].photo_id, "p3");
        assert!(snapshot[1].caption.is_none(), "两源皆空 → None");
        // 快照冻结语义：后续本地 annotate 不影响已冻结快照。
        db::annotations::insert_annotation(&pool, "a3", "p1", "text", &payload("迟到一句"))
            .await
            .unwrap();
        assert!(!snapshot[0].caption.as_deref().unwrap().contains("迟到一句"));
    }

    /// COM-14 屏保只读视图：字段形态 + captions_on 门控 + 进度镜像。
    #[test]
    fn screensaver_view_readonly_shape() {
        let mut s = SlideshowSession::new(
            vec![
                Slide {
                    photo_id: "p0".into(),
                    caption: Some("解说零".into()),
                    taken_at: None,
                },
                Slide {
                    photo_id: "p1".into(),
                    caption: None,
                    taken_at: None,
                },
            ],
            SlideshowConfig::default(),
        );
        s.play().unwrap();
        let view = s.screensaver_view();
        assert_eq!(view.photo_id.as_deref(), Some("p0"));
        assert_eq!(view.caption.as_deref(), Some("解说零"));
        assert_eq!(view.index, 0);
        assert_eq!(view.total, 2);
        assert_eq!(view.state, SlideshowState::Playing);
        assert!((view.progress - 0.0).abs() < f32::EPSILON);
        // 解说关门：屏保 caption=None（视图无控制入口）。
        let mut muted = SlideshowSession::new(
            vec![Slide {
                photo_id: "p0".into(),
                caption: Some("解说零".into()),
                taken_at: None,
            }],
            SlideshowConfig {
                captions_on: false,
                ..Default::default()
            },
        );
        muted.play().unwrap();
        assert!(muted.slide_caption().is_none());
        assert!(muted.screensaver_view().caption.is_none());
        // 空快照屏保视图：photo_id=None、total=0。
        let empty = SlideshowSession::new(Vec::new(), SlideshowConfig::default());
        let ev = empty.screensaver_view();
        assert!(ev.photo_id.is_none() && ev.caption.is_none());
        assert_eq!((ev.index, ev.total), (0, 0));
    }

    /// 跳转：合法下标（含乱序次序映射）+ 越界/空快照 Validation。
    #[test]
    fn jump_maps_order_and_validates() {
        let mut s = SlideshowSession::new(slides(4), SlideshowConfig::default());
        assert!(s.jump(2).is_ok());
        assert_eq!(s.current().unwrap().photo_id, "p2");
        assert_eq!(s.elapsed_ms(), 0);
        // 越界（=快照长度）→ Validation。
        assert!(matches!(s.jump(4), Err(VisionError::Validation(_))));
        // 乱序会话：jump 仍按 slides 下标（内部映射 order 位置）。
        let mut sh = SlideshowSession::new(
            slides(4),
            SlideshowConfig {
                order: PlayOrder::Shuffle,
                shuffle_seed: 9,
                ..Default::default()
            },
        );
        assert!(sh.jump(3).is_ok());
        assert_eq!(sh.current().unwrap().photo_id, "p3");
        // 空快照 jump → Validation。
        let mut empty = SlideshowSession::new(Vec::new(), SlideshowConfig::default());
        assert!(matches!(empty.jump(0), Err(VisionError::Validation(_))));
        // Stopped 态 jump 不改状态（只移索引）。
        sh.stop();
        assert!(sh.jump(1).is_ok());
        assert_eq!(sh.state(), SlideshowState::Stopped);
    }
}

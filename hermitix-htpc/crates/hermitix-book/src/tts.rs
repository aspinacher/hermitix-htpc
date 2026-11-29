//! tts（M7-c）：朗读=当前页高亮跟读（BOO-14，播放非生成）。
//! 页面 book.tts｜功能点 BOO-14（Should：TTS；词典/翻译 Could 不在本模块）｜
//! 契约锚点：05 §368「T 键开启，当前页高亮跟读（播放非生成），媒体键映射上一段/
//! 下一段，持 AudioExclusiveGuard 共享」；01 §460「BOO-14 的 TTS 是播放不是
//! 生成……BOO-23（Edge TTS 外联 / 离线 Piper 60MB+）判定位外，不产出音频文件」。
//!
//! 【施工展开口径】
//! - **纯本地编排**：盘点 book 6 路由无朗读半点（planned 12 端点族禁实现）——
//!   本模块零服务端调用、零端点臆造；分句、跟读状态机、配置钳制全部本地纯函数
//!   （vision slideshow 范式）。
//! - **播放非生成（BOO-14 红线）**：本模块不合成音频、不落盘任何音频文件、
//!   不引入任何 TTS 依赖（libmpv/tts 引擎同理禁）；出声经 `SpeechOutput` 端口
//!   交 app 层音频栈实现，端口只有「播/停/查」三个动作。
//! - **跟读推进**：app 层起播后轮询 `SpeechOutput::is_speaking`，落 false 即
//!   调 `next_segment` 推进高亮（本模块不起线程、不做回调地狱）。
//! - **AudioExclusiveGuard 插桩**（05 §4.1 MED-18 + F12：跨域裁决归 app/guard
//!   层，本模块不持 BackgroundAudioSession）——与 music M6-c `player.rs` 同构
//!   **镜像定义、不跨 crate 依赖**；朗读默认共享态持 guard（不抢影院/音乐），
//!   被抢→降级共享续播+通知，退出恢复无爆音由实现方保证。
//! - 段边界纪律：翻页/切书 → `FollowAlong::from_page_text` 重建（旧实例丢弃，
//!   禁跨页续播——跟读语义=当前页）。

use serde::{Deserialize, Serialize};

use crate::client::BookError;

// ====== BOO-14 分句（当前页文本 → 跟读段表） ======

/// 单段兜底再切上限（字符数）：防单段过长导致高亮步进失灵。
pub const MAX_SEGMENT_CHARS: usize = 120;

/// 句末标点集（分句边界 + 纯标点段剔除判据共用）。
const SENTENCE_PUNCT: [char; 8] = ['。', '！', '？', '；', '…', '.', '!', '?'];

/// 分句：当前页文本 → 跟读段表。规则——
/// - CJK 句末标点（。！？；…) 后必切（`…` 后随另一个 `…` 不切——防连续省略号
///   被逐字切碎）；ASCII `.!?;` 仅在后跟空白/串尾时切（防 "3.14" 小数误切）；
/// - 各段 trim 后非空才收录，**纯标点段**（无实质内容字符，如边界紧邻产生的
///   "；"）同样剔除（空白-only 文本 → 空表，调用方据此提示无文本）；
/// - 超 `MAX_SEGMENT_CHARS` 的段按字符数兜底硬切（跟读高亮步进上限口径）。
///   段文本**含句末标点**（发声语调与高亮区间以整句为单位）。纯函数，无 IO。
pub fn split_segments(text: &str) -> Vec<String> {
    let mut segments: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        current.push(c);
        let next = chars.peek().copied();
        let followed_by_blank = matches!(
            next,
            None | Some(' ') | Some('\t') | Some('\n') | Some('\r')
        );
        let is_boundary = match c {
            '。' | '！' | '？' | '；' | '\n' => true,
            // 连续省略号视为一个终止符（"停……" 不切碎）。
            '…' => next != Some('…'),
            '.' | '!' | '?' | ';' => followed_by_blank,
            _ => false,
        };
        if is_boundary {
            push_segment(&mut segments, &mut current);
        }
    }
    push_segment(&mut segments, &mut current);
    segments
}

fn push_segment(segments: &mut Vec<String>, current: &mut String) {
    let trimmed = current.trim();
    // 纯标点段（无实质内容字符，如句末标点紧邻产生的 "；"）剔除：无可读内容。
    let has_content = trimmed
        .chars()
        .any(|c| !c.is_whitespace() && !SENTENCE_PUNCT.contains(&c));
    if has_content {
        // 超长段兜底硬切（按字符，不按字节：防 UTF-8 中段切开）。
        let count = trimmed.chars().count();
        if count <= MAX_SEGMENT_CHARS {
            segments.push(trimmed.to_string());
        } else {
            let mut chunk = String::new();
            let mut n = 0usize;
            for ch in trimmed.chars() {
                chunk.push(ch);
                n += 1;
                if n == MAX_SEGMENT_CHARS {
                    push_trimmed(segments, &chunk);
                    chunk.clear();
                    n = 0;
                }
            }
            // 末段 trim 后入表（硬切点可能落在内部空白上，防高亮文本带边距）。
            push_trimmed(segments, &chunk);
        }
    }
    current.clear();
}

/// 硬切块 trim 后入表（空块跳过：切点恰落在空白串上）。
fn push_trimmed(segments: &mut Vec<String>, chunk: &str) {
    let t = chunk.trim();
    if !t.is_empty() {
        segments.push(t.to_string());
    }
}

// ====== TtsConfig（BOO-14 朗读配置：语速/音量两旋钮，camelCase JSON） ======

/// 朗读配置两旋钮（app 层视图态持久化形态；落盘由调用方经本地配置存储承接，
/// hermitix-settings 归 app 层——本 crate 不加该依赖，slideshow 同口径）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TtsConfig {
    /// 语速倍率（0.5~2.0）。
    pub rate: f32,
    /// 音量（0.0~1.0）。
    pub volume: f32,
}

impl Default for TtsConfig {
    fn default() -> Self {
        Self {
            rate: 1.0,
            volume: 0.8,
        }
    }
}

/// 配置钳制（NaN/非有限回落默认；越界夹到区间）。纯函数。
pub fn normalize_config(mut c: TtsConfig) -> TtsConfig {
    if !c.rate.is_finite() {
        c.rate = 1.0;
    }
    if !c.volume.is_finite() {
        c.volume = 0.8;
    }
    c.rate = c.rate.clamp(0.5, 2.0);
    c.volume = c.volume.clamp(0.0, 1.0);
    c
}

// ====== SpeechOutput 端口（BOO-14 播放非生成红线） ======

/// 音频栈出口（trait 抽象；真实现归 app 层后端——本 crate 不引入任何音频/TTS
/// 依赖）。BOO-14 红线：出声即播，实现方**不得**落盘音频文件、不得外联 TTS
/// 服务（BOO-23 定位外）。
pub trait SpeechOutput: Send + Sync {
    /// 朗读一段文本（阻塞至该段完成由实现方自定；完成信号以 `is_speaking`
    /// 回落 false 表达）。
    fn speak(&self, text: &str, config: &TtsConfig) -> Result<(), String>;
    /// 停止当前出声（暂停/切段/停止/退出统一收敛点）。
    fn stop(&self);
    /// 是否正在出声（跟读推进的唯一完成信号源）。
    fn is_speaking(&self) -> bool;
}

/// 静音桩（默认/占位实现：不出声、不落盘、不联网）。app 层后端就绪前占位，
/// 与 music player.rs「默认插桩探测器」同口径。
#[derive(Debug, Default)]
pub struct SilentSpeechOutput;

impl SpeechOutput for SilentSpeechOutput {
    fn speak(&self, _text: &str, _config: &TtsConfig) -> Result<(), String> {
        Ok(())
    }
    fn stop(&self) {}
    fn is_speaking(&self) -> bool {
        false
    }
}

// ====== FollowAlong 跟读状态机（纯本地） ======

/// 跟读态。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TtsState {
    /// 未起播（初始/停止后）。
    #[default]
    Idle,
    /// 朗读中（高亮当前段）。
    Speaking,
    /// 暂停（保段号，不出声）。
    Paused,
    /// 当前页跟读完成（末段读完；翻页重建）。
    Finished,
}

/// 当前页跟读实例（分句快照 + 高亮索引 + 态）。翻页/切书 → 重建，禁跨页续播。
#[derive(Debug, Clone)]
pub struct FollowAlong {
    segments: Vec<String>,
    index: usize,
    state: TtsState,
}

impl FollowAlong {
    /// 由当前页文本建表（空文本 → 空段表、Idle；起播时方提示无可朗读文本）。
    pub fn from_page_text(text: &str) -> Self {
        Self {
            segments: split_segments(text),
            index: 0,
            state: TtsState::Idle,
        }
    }

    /// 段数（UI 进度"第 x / n 段"）。
    pub fn segment_count(&self) -> usize {
        self.segments.len()
    }

    /// 当前段文本（Speaking/Paused 有意义；Idle 初始为首段）。
    pub fn current_segment(&self) -> Option<&str> {
        self.segments.get(self.index).map(String::as_str)
    }

    /// 高亮索引（仅 Speaking 态返回 Some——UI 跟读高亮唯一依据）。
    pub fn highlight_index(&self) -> Option<usize> {
        (self.state == TtsState::Speaking).then_some(self.index)
    }

    pub fn state(&self) -> TtsState {
        self.state
    }

    /// 起播（T 键开启）：空段表 → Validation；已 Finished → 重首段起播。
    pub fn start(&mut self) -> Result<(), BookError> {
        if self.segments.is_empty() {
            return Err(BookError::Validation(String::from("当前页无可朗读文本")));
        }
        if self.state == TtsState::Finished {
            self.index = 0;
        }
        self.state = TtsState::Speaking;
        Ok(())
    }

    /// 推进到下一段并朗读（媒体键下一段/当前段读完的推进信号）：
    /// 末段之后 → Finished（不出声）。**会话门控**：仅 Speaking/Paused/Finished
    /// 态响应（Idle=未起播 → no-op，禁媒体键绕过 T 键直接起播且跳过首段）；
    /// 空段表 → no-op。
    pub fn advance(&mut self) -> Result<bool, BookError> {
        if self.segments.is_empty() || self.state == TtsState::Idle {
            return Ok(false);
        }
        if self.index + 1 < self.segments.len() {
            self.index += 1;
            self.state = TtsState::Speaking;
            Ok(true)
        } else {
            self.state = TtsState::Finished;
            Ok(false)
        }
    }

    /// 回退到上一段（媒体键上一段）：首段不前翻；Finished 态回末段。
    /// **会话门控**同 `advance`（Idle → no-op）。
    pub fn rewind(&mut self) -> Result<bool, BookError> {
        if self.segments.is_empty() || self.state == TtsState::Idle {
            return Ok(false);
        }
        if self.state == TtsState::Finished {
            self.index = self.segments.len() - 1;
            self.state = TtsState::Speaking;
            return Ok(true);
        }
        if self.index > 0 {
            self.index -= 1;
            self.state = TtsState::Speaking;
            Ok(true)
        } else {
            Ok(false)
        }
    }

    /// 暂停（保段号；由 `pause_follow` 一并 stop 出声）。
    pub fn pause(&mut self) {
        if self.state == TtsState::Speaking {
            self.state = TtsState::Paused;
        }
    }

    /// 恢复（Paused → Speaking，重出当前段）。
    pub fn resume(&mut self) {
        if self.state == TtsState::Paused {
            self.state = TtsState::Speaking;
        }
    }

    /// 停止（T 键关闭/退出跟读）：回 Idle、段号归零（下次起播重头）。
    pub fn stop(&mut self) {
        self.state = TtsState::Idle;
        self.index = 0;
    }
}

// ====== 跟读编排（端口 + 状态机 + 配置接线；调用方驱动） ======

/// T 键开启：起播并出声首段（空页文本 → Validation）。
pub fn start_follow(
    out: &dyn SpeechOutput,
    config: &TtsConfig,
    fa: &mut FollowAlong,
) -> Result<(), BookError> {
    fa.start()?;
    speak_current(out, config, fa)
}

/// 出声当前段（ Speaking 态才发声；其余态只转态不出声——防暂停/停止后鬼音）。
fn speak_current(
    out: &dyn SpeechOutput,
    config: &TtsConfig,
    fa: &FollowAlong,
) -> Result<(), BookError> {
    if fa.state != TtsState::Speaking {
        return Ok(());
    }
    let text = fa
        .current_segment()
        .ok_or_else(|| BookError::Validation(String::from("当前页无可朗读文本")))?;
    out.speak(text, config).map_err(BookError::Internal)
}

/// 媒体键/读完信号：推进下一段并出声；末段后置 Finished（不出声）。
/// 会话外（Idle）→ no-op（不发声、不发 stop——禁媒体键绕过 T 键起播）。
pub fn next_segment(
    out: &dyn SpeechOutput,
    config: &TtsConfig,
    fa: &mut FollowAlong,
) -> Result<(), BookError> {
    if fa.state() == TtsState::Idle {
        return Ok(());
    }
    if fa.advance()? {
        speak_current(out, config, fa)?;
    } else {
        out.stop();
    }
    Ok(())
}

/// 媒体键上一段：回退并重出声；首页/空表/会话外（Idle）no-op。
pub fn prev_segment(
    out: &dyn SpeechOutput,
    config: &TtsConfig,
    fa: &mut FollowAlong,
) -> Result<(), BookError> {
    if fa.rewind()? {
        speak_current(out, config, fa)?;
    }
    Ok(())
}

/// 暂停（停出声、保段号）。
pub fn pause_follow(out: &dyn SpeechOutput, fa: &mut FollowAlong) {
    out.stop();
    fa.pause();
}

/// 恢复（重出当前段）。
pub fn resume_follow(
    out: &dyn SpeechOutput,
    config: &TtsConfig,
    fa: &mut FollowAlong,
) -> Result<(), BookError> {
    fa.resume();
    speak_current(out, config, fa)
}

/// 停止（停出声 + 回 Idle；T 键再次关闭/翻页统一出口）。
pub fn stop_follow(out: &dyn SpeechOutput, fa: &mut FollowAlong) {
    out.stop();
    fa.stop();
}

// ====== MED-18 AudioExclusiveGuard 插桩（05 §4.1 + F12；music M6-c 同构镜像） ======

/// 插桩互斥态（真实裁决归 app/guard 层；本模块只登记态与通知出口）。
/// 朗读默认共享态（05 §368「持 AudioExclusiveGuard 共享」——不抢影院/音乐）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GuardMode {
    /// 共享态（他域也在播时的共存态；AudioExclusiveGuard 初态）。
    #[default]
    Shared,
    /// 互斥态（本域独占音频输出）。
    Exclusive,
}

/// 互斥请求结果（插桩语义：本模块不是真 Guard，只表达意图登记后的态迁移）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GuardDecision {
    /// 取得互斥（后到者胜：跨域抢占交互归 app/guard 层执行）。
    Granted,
    /// 降级共享续播（不抢、不静音、通知用户；05 §4.1 MED-18 正解第三条）。
    DegradedShared { reason: String },
}

/// Guard 通知汇（app/guard 层注入；退化/恢复都必须通知用户，禁静默）。
pub trait GuardSink: Send + Sync {
    fn on_degraded(&self, reason: &str);
    fn on_restored(&self);
}

/// AudioExclusiveGuard 插桩（**F12：BackgroundAudioSession 收敛 app 层，本
/// 模块不持会话、不做跨域裁决**）：状态机 + 通知出口，供 app/guard 层回调驱动。
#[derive(Default)]
pub struct AudioExclusiveGuard {
    mode: GuardMode,
    sink: Option<std::sync::Arc<dyn GuardSink>>,
}

impl AudioExclusiveGuard {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_sink(sink: std::sync::Arc<dyn GuardSink>) -> Self {
        Self {
            mode: GuardMode::Shared,
            sink: Some(sink),
        }
    }

    pub fn mode(&self) -> GuardMode {
        self.mode
    }

    /// 请求互斥（意图登记；后到者胜语义的跨域执行归 app/guard 层）。
    pub fn request_exclusive(&mut self) -> GuardDecision {
        self.mode = GuardMode::Exclusive;
        GuardDecision::Granted
    }

    /// 被跨域抢占 → 降级共享续播 + 通知（MED-18：降级共享+通知）。
    pub fn notify_degraded(&mut self, reason: &str) {
        self.mode = GuardMode::Shared;
        if let Some(sink) = &self.sink {
            sink.on_degraded(reason);
        }
    }

    /// 他域退出 → 恢复互斥 + 通知（MED-18：退出恢复无爆音由实现方保证）。
    pub fn notify_restored(&mut self) {
        self.mode = GuardMode::Exclusive;
        if let Some(sink) = &self.sink {
            sink.on_restored();
        }
    }

    /// 主动退出 → 回共享态（不通知：本域主动让出非降级事件）。
    pub fn release(&mut self) {
        self.mode = GuardMode::Shared;
    }
}

impl std::fmt::Debug for AudioExclusiveGuard {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AudioExclusiveGuard")
            .field("mode", &self.mode)
            .field("sink", &self.sink.is_some())
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    // ====== 分句族（BOO-14 当前页 → 段表） ======

    #[test]
    fn split_segments_cjk_and_ascii_boundary() {
        // 段文本含句末标点（发声/高亮以整句为单位）。
        assert_eq!(split_segments("你好。世界！"), vec!["你好。", "世界！"]);
        assert_eq!(
            split_segments("Hello world. Next one."),
            vec!["Hello world.", "Next one."]
        );
        // 问号/分号 + 换行均为边界；连续省略号不切碎。
        assert_eq!(split_segments("走？\n停……；来"), vec!["走？", "停……", "来"]);
    }

    #[test]
    fn split_segments_keeps_decimal_and_skips_blank() {
        // ASCII '.' 后非空白不切（小数 guard）。
        assert_eq!(split_segments("pi is 3.14 ok"), vec!["pi is 3.14 ok"]);
        // 空白-only 与空文本 → 空表。
        assert!(split_segments("").is_empty());
        assert!(split_segments("   \n\t ").is_empty());
        // 段内 trim（标点后空格不产空段）。
        assert_eq!(split_segments("你好。 世界。"), vec!["你好。", "世界。"]);
    }

    #[test]
    fn split_segments_hard_splits_overlong() {
        let long: String = "字".repeat(MAX_SEGMENT_CHARS * 2 + 7);
        let segs = split_segments(&long);
        assert_eq!(segs.len(), 3, "超长段硬切");
        assert_eq!(segs[0].chars().count(), MAX_SEGMENT_CHARS);
        assert_eq!(segs[1].chars().count(), MAX_SEGMENT_CHARS);
        assert_eq!(segs[2].chars().count(), 7);
        // 切点落在内部空白上：块 trim 后入表（禁高亮文本带边距空格）。
        let spaced: String = "字".repeat(MAX_SEGMENT_CHARS - 1) + " " + "语语语";
        let spaced_segs = split_segments(&spaced);
        assert_eq!(spaced_segs.len(), 2, "119字+空格+3语 硬切两块");
        assert_eq!(spaced_segs[0].chars().count(), MAX_SEGMENT_CHARS - 1);
        assert_eq!(spaced_segs[1], "语语语", "末块 trim 无前导空格");
        assert!(
            !spaced_segs[0].ends_with(' '),
            "全尺寸块也 trim（边界恰落空格）"
        );
    }

    // ====== 配置钳制族 ======

    #[test]
    fn config_clamp_and_json_shape() {
        let c = normalize_config(TtsConfig {
            rate: 9.0,
            volume: -1.0,
        });
        assert_eq!(c.rate, 2.0, "语速钳上界");
        assert_eq!(c.volume, 0.0, "音量钳下界");
        let nan = normalize_config(TtsConfig {
            rate: f32::NAN,
            volume: f32::INFINITY,
        });
        assert_eq!(nan, TtsConfig::default(), "非有限回落默认");
        let json = serde_json::to_string(&TtsConfig::default()).unwrap();
        assert!(json.contains("\"rate\":1.0"), "实际 {json}");
        assert!(json.contains("\"volume\":0.8"));
        let back: TtsConfig = serde_json::from_str(&json).unwrap();
        assert_eq!(back, TtsConfig::default());
    }

    // ====== 跟读状态机 + 编排族 ======

    struct RecorderSpeechOutput {
        spoken: Mutex<Vec<String>>,
        stops: Mutex<usize>,
    }

    impl RecorderSpeechOutput {
        fn new() -> Self {
            Self {
                spoken: Mutex::new(Vec::new()),
                stops: Mutex::new(0),
            }
        }
        fn spoken(&self) -> Vec<String> {
            self.spoken.lock().unwrap().clone()
        }
        fn stops(&self) -> usize {
            *self.stops.lock().unwrap()
        }
    }

    impl SpeechOutput for RecorderSpeechOutput {
        fn speak(&self, text: &str, _config: &TtsConfig) -> Result<(), String> {
            self.spoken.lock().unwrap().push(text.to_string());
            Ok(())
        }
        fn stop(&self) {
            *self.stops.lock().unwrap() += 1;
        }
        fn is_speaking(&self) -> bool {
            false
        }
    }

    fn page_fa() -> FollowAlong {
        FollowAlong::from_page_text("第一段。第二段！第三段？")
    }

    #[test]
    fn follow_start_speak_next_prev_finish() {
        let out = RecorderSpeechOutput::new();
        let cfg = TtsConfig::default();
        let mut fa = page_fa();
        assert_eq!(fa.segment_count(), 3);
        assert_eq!(fa.highlight_index(), None, "未起播无高亮");

        start_follow(&out, &cfg, &mut fa).unwrap();
        assert_eq!(fa.highlight_index(), Some(0));
        assert_eq!(out.spoken(), vec!["第一段。"]);

        next_segment(&out, &cfg, &mut fa).unwrap();
        assert_eq!(fa.highlight_index(), Some(1));
        assert_eq!(out.spoken(), vec!["第一段。", "第二段！"]);

        // 首段不前翻。
        prev_segment(&out, &cfg, &mut fa).unwrap();
        assert_eq!(fa.highlight_index(), Some(0));
        prev_segment(&out, &cfg, &mut fa).unwrap();
        assert_eq!(fa.highlight_index(), Some(0), "首页再 prev no-op");
        assert_eq!(out.spoken().len(), 3, "rewind 到 0 重出一次");

        // 推到末段 → Finished（不出声、不高亮）。
        next_segment(&out, &cfg, &mut fa).unwrap(); // → 1
        next_segment(&out, &cfg, &mut fa).unwrap(); // → 2
        next_segment(&out, &cfg, &mut fa).unwrap(); // 末段后 Finished
        assert_eq!(fa.state(), TtsState::Finished);
        assert_eq!(fa.highlight_index(), None);
        assert_eq!(out.spoken().len(), 5, "末段后无新增出声");

        // Finished + prev → 回末段重出。
        prev_segment(&out, &cfg, &mut fa).unwrap();
        assert_eq!(fa.highlight_index(), Some(2));
        assert_eq!(out.spoken().len(), 6);
    }

    #[test]
    fn follow_media_keys_noop_outside_session() {
        // 会话门控回归：T 键未开启（Idle）时媒体键 next/prev 不得起播、不得跳过
        // 首段、不得发声或发 stop——禁绕过 T 键直接进朗读。
        let out = RecorderSpeechOutput::new();
        let cfg = TtsConfig::default();
        let mut fa = page_fa();
        next_segment(&out, &cfg, &mut fa).unwrap();
        prev_segment(&out, &cfg, &mut fa).unwrap();
        assert_eq!(fa.state(), TtsState::Idle, "会话外态不变");
        assert_eq!(fa.highlight_index(), None);
        assert!(out.spoken().is_empty(), "会话外禁发声");
        assert_eq!(out.stops(), 0, "会话外禁发 stop");
        // 起播后会话内正常（门控不放行 Speaking/Paused/Finished）。
        start_follow(&out, &cfg, &mut fa).unwrap();
        assert_eq!(fa.highlight_index(), Some(0));
        next_segment(&out, &cfg, &mut fa).unwrap();
        assert_eq!(fa.highlight_index(), Some(1));
        // 停止后回到 Idle：媒体键再次失效。
        stop_follow(&out, &mut fa);
        next_segment(&out, &cfg, &mut fa).unwrap();
        assert_eq!(fa.highlight_index(), None);
        assert_eq!(out.spoken().len(), 2, "停止后媒体键无新增发声");
    }

    #[test]
    fn follow_pause_resume_and_stop() {
        let out = RecorderSpeechOutput::new();
        let cfg = TtsConfig::default();
        let mut fa = page_fa();

        start_follow(&out, &cfg, &mut fa).unwrap();
        next_segment(&out, &cfg, &mut fa).unwrap();
        assert_eq!(fa.highlight_index(), Some(1));

        pause_follow(&out, &mut fa);
        assert_eq!(fa.state(), TtsState::Paused);
        assert_eq!(fa.highlight_index(), None, "暂停无高亮");
        assert_eq!(out.stops(), 1, "暂停停出声");

        resume_follow(&out, &cfg, &mut fa).unwrap();
        assert_eq!(fa.highlight_index(), Some(1), "恢复保段号");
        assert_eq!(out.spoken().last().unwrap(), "第二段！", "恢复重出当前段");

        stop_follow(&out, &mut fa);
        assert_eq!(fa.state(), TtsState::Idle);
        assert_eq!(fa.highlight_index(), None);
        assert_eq!(out.stops(), 2, "停止停出声");

        // 停止后起播重头（stop 归零段号）。
        start_follow(&out, &cfg, &mut fa).unwrap();
        assert_eq!(fa.highlight_index(), Some(0));
    }

    #[test]
    fn follow_empty_page_rejected_and_noop() {
        let out = RecorderSpeechOutput::new();
        let cfg = TtsConfig::default();
        let mut fa = FollowAlong::from_page_text("   ");
        let err = start_follow(&out, &cfg, &mut fa).expect_err("空页起播应拒");
        assert!(
            matches!(err, BookError::Validation(ref m) if m.contains("无可朗读")),
            "空页起播: {err:?}"
        );
        assert!(out.spoken().is_empty(), "空页禁出声");
        // 空段表推进/回退 no-op（不抛错）。
        next_segment(&out, &cfg, &mut fa).unwrap();
        prev_segment(&out, &cfg, &mut fa).unwrap();
        assert_eq!(fa.state(), TtsState::Idle);
    }

    #[test]
    fn speak_current_skips_non_speaking_state() {
        // 鬼音防护：Paused 态直接推进不出声——pause 后 advance 至 Speaking
        // 才发声（stop_follow 后的 pause 路径不出鬼音）。
        let out = RecorderSpeechOutput::new();
        let cfg = TtsConfig::default();
        let mut fa = page_fa();
        start_follow(&out, &cfg, &mut fa).unwrap();
        pause_follow(&out, &mut fa);
        assert_eq!(fa.state(), TtsState::Paused);
        // 暂停态推进：advance → Speaking → 正常出声当前（新）段。
        next_segment(&out, &cfg, &mut fa).unwrap();
        assert_eq!(fa.highlight_index(), Some(1));
        assert_eq!(out.spoken().last().unwrap(), "第二段！");
        // 再来一次 pause 后 stop：无新增出声。
        let before = out.spoken().len();
        pause_follow(&out, &mut fa);
        stop_follow(&out, &mut fa);
        assert_eq!(out.spoken().len(), before, "pause+stop 无鬼音");
    }

    // ====== Guard 插桩族（05 §4.1 MED-18；与 music M6-c 同构） ======

    struct CountingSink {
        degraded: Mutex<Vec<String>>,
        restored: Mutex<usize>,
    }

    impl CountingSink {
        fn new() -> Self {
            Self {
                degraded: Mutex::new(Vec::new()),
                restored: Mutex::new(0),
            }
        }
    }

    impl GuardSink for CountingSink {
        fn on_degraded(&self, reason: &str) {
            self.degraded.lock().unwrap().push(reason.to_string());
        }
        fn on_restored(&self) {
            *self.restored.lock().unwrap() += 1;
        }
    }

    #[test]
    fn guard_shared_default_and_degrade_restore_cycle() {
        let sink = std::sync::Arc::new(CountingSink::new());
        let mut guard = AudioExclusiveGuard::with_sink(sink.clone());
        // 朗读默认共享态（05 §368：不抢影院/音乐）。
        assert_eq!(guard.mode(), GuardMode::Shared);

        guard.request_exclusive();
        assert_eq!(guard.mode(), GuardMode::Exclusive);
        assert_eq!(guard.request_exclusive(), GuardDecision::Granted);

        guard.notify_degraded("影院放映抢占");
        assert_eq!(guard.mode(), GuardMode::Shared, "被抢降级共享");
        assert_eq!(sink.degraded.lock().unwrap().as_slice(), ["影院放映抢占"]);

        guard.notify_restored();
        assert_eq!(guard.mode(), GuardMode::Exclusive, "他域退出恢复");
        assert_eq!(*sink.restored.lock().unwrap(), 1);

        guard.release();
        assert_eq!(guard.mode(), GuardMode::Shared, "主动退出不通知");
        assert_eq!(*sink.restored.lock().unwrap(), 1, "release 不误发恢复");
    }

    #[test]
    fn guard_without_sink_never_panics() {
        let mut guard = AudioExclusiveGuard::new();
        guard.request_exclusive();
        guard.notify_degraded("x");
        guard.notify_restored();
        guard.release();
        assert_eq!(guard.mode(), GuardMode::Shared);
    }
}

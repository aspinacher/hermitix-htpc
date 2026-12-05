//! book.reader UI：阅读器窗口（RT-3：GTK 阅读面 + 排版四旋钮 + 翻页三输入之
//! 边缘/键盘两面 + 书签/目录抽屉 + TTS 跟读面板 + 沉浸夜间）。
//!
//! 契约锚点（05 §368「阅读器：沉浸全屏 + 工具栏自动隐藏；Aa 排版面板四旋钮
//! （字号 12~32px clamp、行距 1.2~2.0、边距 0~0.25、主题 light/dark/sepia）·
//! 全局 font_scale 叠加；翻页三方式（点边缘/方向键/音量键）；书签/目录抽屉/
//! 进度条」+ 05 §143 `clamp(book.font_size × font_scale, 12, 32)`；01 §460
//! BOO-14「播放非生成」）：
//! - **UI/域隔离（D-RT-01）**：本模块**不依赖 hermitix-book**；ReaderTheme/
//!   Typography/ReadingPosition/PageView/TtsConfig 等均为域类型**镜像**
//!   （同 LoginRequest/MediaRequest 范式），判据须与 `crates/hermitix-book`
//!   同源更新并双跑单测（域 docs：`docs/需求文档/领域细分/书籍领域/契约盘点.md`；
//!   RT-1 收官笔：`docs/方案文档/总体方案/交接记录/阅读底座.md`）。
//! - **零直连零持有**：阅读本地读写（EPUB 解析/分页/书签/进度投影）与出声
//!   （SpeechOutput）全部归 app 组装层（RT-4）；本页只发 `ReaderRequest`、
//!   渲染 `ReaderEvent`，零 SQL、零网络、零文件 IO。
//! - **视图态本地化**：排版四旋钮/TTS 两旋钮为**客户端视图态**（BOO-12 同款
//!   口径），本页持有并即时生效；持久化（ConfigStore `[reader]`/`[tts]` 段）
//!   归 RT-4 经 `Repaginate`/`TtsStart` 请求载荷间接承接。
//! - **音量键翻页归 app 层**（D-RT-03）：本页实现边缘点击 + 键盘（←/→/↑/↓/
//!   空格/PageUp/PageDown）两面；音量键需系统媒体键监听，属 app 输入面。
//! - **边界沉默**：首页前翻/末页后翻为 no-op（can_turn 前置判据），禁越界
//!   NaN 或 0 页书 panic。
//!
//! 冒烟钩子（`inject_loaded`/`activate_*`/`simulate_tap`）：同 media.rs 定位——
//! 无桥环境驱动页面状态机的测试注入面；生产事件只从 `ReaderEvent` 来。

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use async_channel::Sender;
use gtk4::gdk;
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{
    Adjustment, Align, Box as GtkBox, Button, Label, ListBox, ListBoxRow, Orientation, Overlay,
    ProgressBar, ScrolledWindow, SpinButton,
};

// ====== 阅读器行为常量（设计令牌，非配置项；改值须同步 §368 口径与单测） ======

/// 工具栏自动隐藏延时（05 §368「工具栏自动隐藏」；任务口径 3s）。
pub const TOOLBAR_AUTO_HIDE_MS: u64 = 3_000;

/// 排版切换重排防抖（FM-BOO-12「切换 ≤1s 生效」：旋钮连续转动只发末次）。
pub const REPAGINATE_DEBOUNCE_MS: u64 = 300;

/// 边缘点击翻页判定区（点屏幕左/右 1/4=翻页；中段=唤出工具栏）。
pub const EDGE_ZONE_RATIO: f32 = 0.25;

// ====== 域镜像（D-RT-01：判据与 hermitix-book 同源；边界由单测双钉） ======

/// 阅读主题（域 `hermitix_book::reader::ReaderTheme` 镜像：三闭集）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ReaderTheme {
    /// 日间浅色。
    #[default]
    Light,
    /// 夜间深色（N 键切换目标）。
    Dark,
    /// 护眼米黄（域缺省日间态）。
    Sepia,
}

impl ReaderTheme {
    /// 闭集序（设置面三 chips 同序）。
    pub const ALL: [ReaderTheme; 3] = [ReaderTheme::Light, ReaderTheme::Dark, ReaderTheme::Sepia];

    /// 中文标签（设置面 chips 文案）。
    pub const fn label(self) -> &'static str {
        match self {
            ReaderTheme::Light => "浅色",
            ReaderTheme::Dark => "深色",
            ReaderTheme::Sepia => "护眼",
        }
    }

    /// 机器值（与域 `as_str` 一致：持久化/请求载荷用）。
    pub const fn as_str(self) -> &'static str {
        match self {
            ReaderTheme::Light => "light",
            ReaderTheme::Dark => "dark",
            ReaderTheme::Sepia => "sepia",
        }
    }

    /// 解析（小写；未知 → None，禁兜底默认假值）。
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "light" => Some(ReaderTheme::Light),
            "dark" => Some(ReaderTheme::Dark),
            "sepia" => Some(ReaderTheme::Sepia),
            _ => None,
        }
    }
}

/// 排版四旋钮钳制区间（域 `reader.rs` 常量镜像：05 §368）。
pub const FONT_SIZE_MIN: f32 = 12.0;
pub const FONT_SIZE_MAX: f32 = 32.0;
pub const LINE_HEIGHT_MIN: f32 = 1.2;
pub const LINE_HEIGHT_MAX: f32 = 2.0;
pub const MARGIN_MIN: f32 = 0.0;
pub const MARGIN_MAX: f32 = 0.25;

/// 排版四旋钮（域 `Typography` 镜像： viewpoint 视图态，缺省=域缺省
/// 16.0/1.6/0.1/Sepia，与 config.example.toml `[book]` 同源）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Typography {
    /// 字号（px）。
    pub font_size: f32,
    /// 行距倍率。
    pub line_height: f32,
    /// 页边距（占屏宽比，左右各半）。
    pub margin: f32,
    /// 阅读主题。
    pub theme: ReaderTheme,
}

impl Default for Typography {
    fn default() -> Self {
        Self {
            font_size: 16.0,
            line_height: 1.6,
            margin: 0.1,
            theme: ReaderTheme::Sepia,
        }
    }
}

/// 钳制（域 `normalize_typography` 镜像：NaN/非有限回落缺省后夹区间）。
pub fn normalize_typography(mut t: Typography) -> Typography {
    if !t.font_size.is_finite() {
        t.font_size = Typography::default().font_size;
    }
    if !t.line_height.is_finite() {
        t.line_height = Typography::default().line_height;
    }
    if !t.margin.is_finite() {
        t.margin = Typography::default().margin;
    }
    t.font_size = t.font_size.clamp(FONT_SIZE_MIN, FONT_SIZE_MAX);
    t.line_height = t.line_height.clamp(LINE_HEIGHT_MIN, LINE_HEIGHT_MAX);
    t.margin = t.margin.clamp(MARGIN_MIN, MARGIN_MAX);
    t
}

/// 生效字号（域 `effective_font_size` 镜像：05 §143 `clamp(字号×font_scale,
/// 12, 32)`；scale 非正/非有限按 1.0）。
pub fn effective_font_size(t: &Typography, font_scale: f32) -> f32 {
    let scale = if font_scale.is_finite() && font_scale > 0.0 {
        font_scale
    } else {
        1.0
    };
    (t.font_size * scale).clamp(FONT_SIZE_MIN, FONT_SIZE_MAX)
}

/// 移除槽内的待触发定时源（防抖重排/工具栏自动收起共用）。
///
/// glib `SourceId::remove` 对失效 id 直接 panic：一次性 once 源触发后即自行
/// 销毁，而槽内仍持有已触发的 id——再次排程时无判活直移除即踩雷（RT-6 期
/// 冒烟同步段无主循环迭代间隙未暴露；真机连续交互必现）。故 find 判活后
/// 再移除。调用点恒在主线程同步段（交互回调/主循环单次迭代内），判活与
/// 移除之间无到期窗口。
fn remove_pending_source(slot: &RefCell<Option<glib::SourceId>>) {
    let Some(id) = slot.borrow_mut().take() else {
        return;
    };
    if glib::MainContext::default()
        .find_source_by_id(&id)
        .is_some()
    {
        id.remove();
    }
}

/// P-RT-20：阅读器运行期字号档同步槽——壳层 reader 页构建后登记 Some
/// （闭包 = `ReaderPage::set_font_scale` 受调信道）；None=阅读器渠道未接线
/// 或设置页变更后无阅读器页可推达。壳层/app 冒烟经此取证登记态与推达行为，
/// 收口「font_scale 构期快照永久失效」缺口。类型别名收 clippy::type_complexity。
pub type FontScaleSyncCell = Rc<RefCell<Option<Rc<dyn Fn(f32)>>>>;

/// 大字判定（域 `is_large_text` 镜像：≥18px 触发排版面板大字模式）。
pub fn is_large_text(effective_font_px: f32) -> bool {
    effective_font_px >= 18.0
}

/// 翻页方向（域 `PageTurn` 镜像）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageTurn {
    /// 上一页。
    Prev,
    /// 下一页。
    Next,
}

/// 阅读位置（域 `ReadingPosition` 镜像：book_id + 1 基页 + 总页未知 Option）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadingPosition {
    /// 服务端 book id（进度/书签键）。
    pub book_id: String,
    /// 当前页（1 基）。
    pub page: i64,
    /// 总页数（None=未探测，不钳翻页）。
    pub total_pages: Option<i64>,
}

/// 可翻判据（边界沉默前置：无 total 或 total=0 空书时保守判定）。
pub fn can_turn(position: &ReadingPosition, turn: PageTurn) -> bool {
    match turn {
        PageTurn::Prev => position.page > 1,
        PageTurn::Next => match position.total_pages {
            Some(total) if total >= 1 => position.page < total,
            _ => false,
        },
    }
}

/// 翻页（域 `turn_page` 镜像：saturating 恒推进；边界沉默由 UI 侧
/// `can_turn` 前置判据承担——镜像保持域语义，不自行加哨）。
pub fn turn_page(position: &ReadingPosition, turn: PageTurn) -> ReadingPosition {
    let mut next = position.clone();
    next.page = match turn {
        PageTurn::Prev => next.page.saturating_sub(1).max(1),
        PageTurn::Next => match next.total_pages {
            Some(total) if total >= 1 => next.page.saturating_add(1).min(total),
            _ => next.page.saturating_add(1),
        },
    };
    next
}

/// 进度百分比（域 `page_percent` 镜像：i128 中间计算防溢出；钳制在 i128 上
/// 完成后回落 i64——比域的 `as i64` 先行多一层大页数保护，值域等价）。
pub fn page_percent(position: &ReadingPosition) -> i64 {
    match position.total_pages {
        Some(total) if total > 0 && position.page > 0 => {
            let page = position.page.min(total) as i128;
            (page * 100 / total as i128).clamp(0, 100) as i64
        }
        _ => 0,
    }
}

/// 阅读视口（域 `Viewport` 镜像：px；UI 按内容区实际尺寸回传）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Viewport {
    pub width_px: f32,
    pub height_px: f32,
}

/// 单页视图（域 `PageView` 镜像：chapter=章节序号；text=本页正文）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageView {
    pub chapter: usize,
    pub text: String,
}

/// 目录条目（域 `epub::TocEntry` 镜像：label 展示 + chapter 章节下标）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TocRow {
    pub label: String,
    pub chapter: usize,
}

/// 书签 kind 闭集（域 `reader::BOOKMARK_KIND_*` 镜像）。
pub const BOOKMARK_KIND_BOOKMARK: &str = "bookmark";
pub const BOOKMARK_KIND_NOTE: &str = "note";

/// 书签行（域 `db::bookmarks::BookmarkRow` 的 UI 镜像：本地累积 + 不透明
/// position 原样透传；updated_at 服务端 ISO-8601 原串）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BookmarkRow {
    pub id: String,
    pub book_id: String,
    /// "bookmark" | "note"（闭集；UI 只读不写语义）。
    pub kind: String,
    /// 位置不透明串（BOO-G03：UI 自签 "p{页}"，解析只认自签）。
    pub position: Option<String>,
    pub note: Option<String>,
    pub color: Option<String>,
    pub updated_at: Option<String>,
}

/// 跟读态（域 `tts::TtsState` 镜像）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ReaderTtsState {
    /// 未起播（初始/停止后）。
    #[default]
    Idle,
    /// 朗读中（高亮当前段）。
    Speaking,
    /// 暂停（保段号，不出声）。
    Paused,
    /// 本页跟读完成。
    Finished,
}

/// 朗读配置两旋钮（域 `tts::TtsConfig` 镜像：语速/音量）。
#[derive(Debug, Clone, Copy, PartialEq)]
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

/// 配置钳制（域 `normalize_config` 镜像：NaN/非有限回落默认；越界夹区间）。
pub fn normalize_config(mut c: TtsConfig) -> TtsConfig {
    if !c.rate.is_finite() {
        c.rate = TtsConfig::default().rate;
    }
    if !c.volume.is_finite() {
        c.volume = TtsConfig::default().volume;
    }
    c.rate = c.rate.clamp(0.5, 2.0);
    c.volume = c.volume.clamp(0.0, 1.0);
    c
}

/// 单段兜底再切上限（域 `MAX_SEGMENT_CHARS` 镜像）。
pub const MAX_SEGMENT_CHARS: usize = 120;

/// 句末标点集（域 `SENTENCE_PUNCT` 镜像）。
const SENTENCE_PUNCT: [char; 8] = ['。', '！', '？', '；', '…', '.', '!', '?'];

/// 分句（域 `split_segments` 镜像：CJK 句末标点后必切、ASCII `.!?;` 后随
/// 空白/串尾才切、纯标点段剔除、超长段按字符兜底硬切）。纯函数，无 IO。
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
    let has_content = trimmed
        .chars()
        .any(|c| !c.is_whitespace() && !SENTENCE_PUNCT.contains(&c));
    if has_content {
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
            push_trimmed(segments, &chunk);
        }
    }
    current.clear();
}

fn push_trimmed(segments: &mut Vec<String>, chunk: &str) {
    let t = chunk.trim();
    if !t.is_empty() {
        segments.push(t.to_string());
    }
}

// ====== 阅读器页纯函数（UI 侧判据；镜像族之外的本页自有逻辑） ======

/// 边缘点击判定区（点屏幕左/右 1/4=翻页；中段=唤出工具栏）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EdgeAction {
    /// 左缘 → 上一页。
    Prev,
    /// 中段 → 工具栏显隐。
    Center,
    /// 右缘 → 下一页。
    Next,
}

/// x 落点（0..1 归一）→ 动作；NaN/越界中段安全（NaN 比较假 → Center）。
pub fn edge_action(x_ratio: f32) -> EdgeAction {
    if x_ratio.is_finite() && x_ratio < EDGE_ZONE_RATIO {
        EdgeAction::Prev
    } else if x_ratio.is_finite() && x_ratio >= 1.0 - EDGE_ZONE_RATIO {
        EdgeAction::Next
    } else {
        EdgeAction::Center
    }
}

/// N 夜间切换（Dark→Sepia 日间态；其余→Dark；幂等可逆）。
pub fn night_toggle(current: ReaderTheme) -> ReaderTheme {
    match current {
        ReaderTheme::Dark => ReaderTheme::Sepia,
        _ => ReaderTheme::Dark,
    }
}

/// 章 → 首页（1 基；`chapter_starts` 末位哨兵=总页数；越界 None）。
pub fn chapter_first_page(chapter_starts: &[usize], chapter: usize) -> Option<i64> {
    chapter_starts.get(chapter).map(|start| *start as i64 + 1)
}

/// 解析本页自签位置串（"p42"/"42" → Some(42)；拒 0/负/非数字/空）。
pub fn parse_page_position(value: &str) -> Option<i64> {
    let trimmed = value.trim();
    let digits = trimmed.strip_prefix('p').unwrap_or(trimmed);
    let page: i64 = digits.parse().ok()?;
    (page >= 1).then_some(page)
}

/// 位置不透明串自签（BOO-G03：服务端语义不透明，客户端自签自解析）。
pub fn page_position_token(page: i64) -> String {
    format!("p{page}")
}

/// 进度条文案三态（total 已知=「第 x / y 页 · z%」；未知/0=「进度未知」）。
pub fn format_progress_line(page: i64, total_pages: Option<i64>, percent: i64) -> String {
    match total_pages {
        Some(total) if total >= 1 => format!("第 {page} / {total} 页 · {percent}%"),
        _ => format!("第 {page} 页 · 进度未知"),
    }
}

/// 跟读面板行文案（四态；空段表=无可朗读文本）。
pub fn format_tts_line(
    state: ReaderTtsState,
    segment_index: usize,
    segment_count: usize,
) -> String {
    if segment_count == 0 {
        return "本页无可朗读文本".to_string();
    }
    let ordinal = segment_index + 1;
    match state {
        ReaderTtsState::Idle => "跟读未开始".to_string(),
        ReaderTtsState::Speaking => format!("朗读中 · 第 {ordinal} / {segment_count} 段"),
        ReaderTtsState::Paused => format!("已暂停 · 第 {ordinal} / {segment_count} 段"),
        ReaderTtsState::Finished => "本页朗读完成".to_string(),
    }
}

/// 书签行人读化（kind →「书签/笔记」；位置可解析→「第 N 页」，否则原样透传
/// 不透明串；note 非空追加）。
pub fn bookmark_line(row: &BookmarkRow) -> String {
    let kind = if row.kind == BOOKMARK_KIND_NOTE {
        "笔记"
    } else {
        "书签"
    };
    let mut line = match row.position.as_deref().and_then(parse_page_position) {
        Some(page) => format!("{kind} · 第 {page} 页"),
        None => format!(
            "{kind} · 位置 {}",
            row.position.as_deref().unwrap_or("未知")
        ),
    };
    if let Some(note) = &row.note {
        if !note.trim().is_empty() {
            line.push_str(&format!(" · {note}"));
        }
    }
    line
}

/// 请求行人读名（失败反馈「{label}失败：{message}」的 label 源）。
pub fn reader_request_label(request: &ReaderRequest) -> String {
    match request {
        ReaderRequest::OpenBook { .. } => "打开书籍",
        ReaderRequest::Repaginate { .. } => "重排版面",
        ReaderRequest::SaveProgress { .. } => "保存进度",
        ReaderRequest::AddBookmark { .. } => "添加书签",
        ReaderRequest::RemoveBookmark { .. } => "删除书签",
        ReaderRequest::TtsStart { .. } => "开始朗读",
        ReaderRequest::TtsPause => "暂停朗读",
        ReaderRequest::TtsResume => "继续朗读",
        ReaderRequest::TtsStop => "停止朗读",
        ReaderRequest::TtsNext => "下一段",
        ReaderRequest::TtsPrev => "上一段",
    }
    .to_string()
}

/// 失败反馈文案（与 media 页同一句式）。
pub fn reader_feedback(request: &str, message: &str) -> String {
    format!("{request}失败：{message}")
}

// ====== 异步桥协议（app 组装层 RT-4 实现执行器；UI 零直连） ======

/// 整书装载快照（app 解析+分页后回传；冒烟注入与 `ReaderEvent::Loaded`
/// 共用同一载荷；改判据与域 `OpenedBook`/`BookLayout` 同源）。
#[derive(Debug, Clone, PartialEq)]
pub struct LoadedBook {
    pub book_id: String,
    pub title: String,
    pub author: Option<String>,
    /// 目录（nav 标签 + 章节下标）。
    pub toc: Vec<TocRow>,
    /// 章节首页表（末位哨兵=总页数）。
    pub chapter_starts: Vec<usize>,
    /// 扁平页表（字符预算分页 v1；P-BOO-12 真实排版接入后降级为预估器）。
    pub pages: Vec<PageView>,
    /// 进度初值（无记录=零态）。
    pub position: ReadingPosition,
    /// 排版初值（视图态；持久化由 RT-4 ConfigStore `[reader]` 承接）。
    pub typography: Typography,
    /// 书签/笔记（本地累积；属主隔离由 app 侧 DB 保）。
    pub bookmarks: Vec<BookmarkRow>,
}

/// 阅读请求（app 侧 tokio 任务执行；结果经 `sender` 回传主循环）。
#[derive(Debug, Clone, PartialEq)]
pub enum ReaderRequest {
    /// 打开书籍（app 侧：read presign → `net::download` 落盘 →
    /// `BookLocalStore::open_epub` → 分页 → `Loaded`）。
    OpenBook { book_id: String },
    /// 重排版面（排版/font_scale/视口变化；app 侧按锚点定位回传
    /// `LayoutChanged`，FM-BOO-12 重排不丢位置）。
    Repaginate {
        book_id: String,
        typography: Typography,
        font_scale: f32,
        viewport: Viewport,
    },
    /// 保存进度（position 不透明串 + percent；app PUT + 本地投影）。
    SaveProgress {
        book_id: String,
        position: String,
        percent: i64,
    },
    /// 新增书签（本地累积；position=当前页自签串）。
    AddBookmark { book_id: String, position: String },
    /// 删除书签（tombstone；属主隔离幂等由 app 侧 DB 保）。
    RemoveBookmark { id: String },
    /// 起播跟读（app 侧建 `FollowAlong::from_page_text` + SpeechOutput 出声；
    /// 携带本页文本与两旋钮视图态——BOO-14 播放非生成：零音频落盘）。
    TtsStart {
        page_text: String,
        config: TtsConfig,
    },
    /// 暂停（保段号；停出声）。
    TtsPause,
    /// 恢复（重出当前段）。
    TtsResume,
    /// 停止（回 Idle、段号归零；翻页/切书统一出口）。
    TtsStop,
    /// 下一段（媒体键；会话门控由 app 侧状态机保）。
    TtsNext,
    /// 上一段（媒体键；首段不前翻）。
    TtsPrev,
}

/// 阅读事件（app 侧回合 GTK 主循环的终态；每请求恰好一个终态事件）。
#[derive(Debug, Clone, PartialEq)]
pub enum ReaderEvent {
    /// 整书装载完成。
    Loaded(LoadedBook),
    /// 重排完成（携带锚点定位后的页位）。
    LayoutChanged {
        pages: Vec<PageView>,
        chapter_starts: Vec<usize>,
        position: ReadingPosition,
    },
    /// 进度保存回执（本地视图态早已推进；失败仅提示不阻断阅读）。
    ProgressSaved { position: ReadingPosition },
    /// 书签列表变更（增/删后重取）。
    BookmarksChanged { bookmarks: Vec<BookmarkRow> },
    /// 跟读态变更（app 侧轮询 `SpeechOutput::is_speaking` 推进后回传）。
    TtsStateChanged {
        state: ReaderTtsState,
        segment_index: usize,
        segment_count: usize,
        current_segment: Option<String>,
    },
    /// 失败（`reader_request_label` 供反馈行人读化）。
    Failed { request: String, message: String },
}

/// 请求执行器（app 注入）：须在**非 GTK 线程**完成（tokio 任务），结果经
/// `sender` 回传主循环。
pub type ReaderRequestFn = Rc<dyn Fn(ReaderRequest, Sender<ReaderEvent>) + 'static>;

/// user_id 实时单元（RT-4 D-RT-14）：`std::sync::Mutex`（非 tokio）——写入方
/// （app session 桥 tokio 任务）持锁仅做克隆赋值、不在持锁期 await；读取方
/// 为 GTK 主线程 `try_lock` 快照，同 media 桥会话槽的线程纪律。UI crate 不
/// 引 tokio 依赖（本类型只用 std）。
pub type UserIdCell = Arc<Mutex<Option<String>>>;

/// user_id 快照（try_lock 非阻塞；写入方持锁微秒级，读侧永不阻塞主线程）。
/// 取锁失败（极端竞争）保守按未登录处理——书签 gate 误判为「未登录」只是
/// 显式反馈，不产生错误写入。
pub fn current_user_id(cell: &UserIdCell) -> Option<String> {
    cell.try_lock().ok().and_then(|guard| guard.clone())
}

/// 阅读器上下文（app 组装层注入；UI 不持有令牌与执行器）。
#[derive(Clone)]
pub struct ReaderPageContext {
    /// 全局 font_scale（外观四档 0.9/1.0/1.25/1.5；构期初值 + P-RT-20 运行期
    /// 同步：壳层外观变更经 `ReaderPage::set_font_scale` 推达本页）。
    pub font_scale: f32,
    /// 当前登录用户 id 实时单元（书签属主键；cell 内 None=未登录——书签动作
    /// 显式禁用并反馈）。改 cell 而非快照的原因：登录发生在壳层构造之后，
    /// 构造期快照会永久 None，使 gate 结构性失效（D-RT-14）。
    pub user_id: UserIdCell,
    /// 退出沉浸（壳层注入：隐藏/关闭阅读器窗；Escape 与工具栏「退出」共用）。
    pub on_exit: Rc<dyn Fn()>,
    pub on_request: ReaderRequestFn,
}

// ====== 阅读器页（GTK；生产事件只从 ReaderEvent 来） ======

/// 阅读器面板枚举（单开纪律：目录/书签/Aa/TTS 四者互斥展开）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ReaderPanel {
    Toc,
    Bookmarks,
    Aa,
    Tts,
}

/// 跟读面板视图态（UI 侧镜像：驱动段表高亮与面板文案；app 回传权威态）。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct TtsView {
    state: ReaderTtsState,
    segment_index: usize,
    segment_count: usize,
}

impl TtsView {
    fn reset(&mut self) {
        *self = Self::default();
    }
}

/// 阅读器页（RT-3：沉浸阅读面 + 四旋钮 + 翻页 + 抽屉 + 跟读面板）。
///
/// Clone 为指针级克隆（GTK 封装类型 + Rc 状态语义），供壳层持有与冒烟驱动。
#[derive(Clone)]
pub struct ReaderPage {
    /// 页根（入壳层阅读器窗；与域页同一 CSS 结构）。
    pub(crate) page: GtkBox,
    // —— 阅读面 ——
    content: GtkBox,
    chapter_label: Label,
    text_label: Label,
    scroll_text: ScrolledWindow,
    segment_list: ListBox,
    scroll_segments: ScrolledWindow,
    hint: Label,
    progress_bar: ProgressBar,
    progress_label: Label,
    // —— 工具栏（3s 自动隐藏）——
    toolbar: GtkBox,
    prev_button: Button,
    next_button: Button,
    toc_button: Button,
    bookmark_button: Button,
    aa_button: Button,
    tts_button: Button,
    night_button: Button,
    exit_button: Button,
    // —— 目录抽屉 ——
    toc_drawer: GtkBox,
    toc_list: ListBox,
    toc_count_label: Label,
    // —— 书签抽屉 ——
    bookmarks_drawer: GtkBox,
    bookmark_list: ListBox,
    bookmark_count_label: Label,
    // —— Aa 排版面板（四旋钮）——
    aa_panel: GtkBox,
    font_spin: SpinButton,
    line_spin: SpinButton,
    margin_spin: SpinButton,
    theme_chips: [Button; 3],
    // —— TTS 跟读面板（两旋钮 + 段控件 + 当前段预览）——
    tts_panel: GtkBox,
    tts_state_label: Label,
    tts_preview_label: Label,
    tts_toggle_button: Button,
    tts_prev_button: Button,
    tts_next_button: Button,
    tts_stop_button: Button,
    rate_spin: SpinButton,
    volume_spin: SpinButton,
    // —— 视图态 ——
    pages: Rc<RefCell<Vec<PageView>>>,
    chapter_starts: Rc<RefCell<Vec<usize>>>,
    toc: Rc<RefCell<Vec<TocRow>>>,
    position: Rc<RefCell<ReadingPosition>>,
    typography: Rc<RefCell<Typography>>,
    font_scale: Rc<Cell<f32>>,
    bookmarks: Rc<RefCell<Vec<BookmarkRow>>>,
    segments: Rc<RefCell<Vec<String>>>,
    tts_view: Rc<RefCell<TtsView>>,
    tts_config: Rc<RefCell<TtsConfig>>,
    /// 旋钮回写抑制位（set_value 回环防护）。
    suppress_knob: Rc<Cell<bool>>,
    hide_source: Rc<RefCell<Option<glib::SourceId>>>,
    repaginate_source: Rc<RefCell<Option<glib::SourceId>>>,
    /// 阅读文本字号 CSS（单提供者实例：load_from_string 换值不累积）。
    text_css: Rc<gtk4::CssProvider>,
    /// 回合通道发送端（app 执行器每次请求克隆一份）。
    events_sender: Sender<ReaderEvent>,
    context: ReaderPageContext,
}

impl ReaderPage {
    pub fn build(context: &ReaderPageContext) -> Self {
        let page = GtkBox::new(Orientation::Vertical, 0);
        page.add_css_class("hermitix-reader");
        page.set_hexpand(true);
        page.set_vexpand(true);

        // —— 阅读面（沉浸表面：章节行 + 文本/段表 + 反馈 + 进度）——
        let content = GtkBox::new(Orientation::Vertical, 10);
        content.add_css_class("hermitix-reader-surface");
        content.set_vexpand(true);
        content.set_hexpand(true);

        let chapter_label = Label::new(None);
        chapter_label.set_halign(Align::Start);
        chapter_label.add_css_class("hermitix-caption");

        let text_label = Label::new(Some("尚未打开书籍"));
        text_label.add_css_class("hermitix-reader-text");
        text_label.set_wrap(true);
        text_label.set_wrap_mode(gtk4::pango::WrapMode::WordChar);
        text_label.set_justify(gtk4::Justification::Fill);
        text_label.set_xalign(0.0);
        text_label.set_yalign(0.0);
        text_label.set_selectable(true);

        let scroll_text = ScrolledWindow::new();
        scroll_text.set_vexpand(true);
        scroll_text.set_hexpand(true);
        scroll_text.set_hscrollbar_policy(gtk4::PolicyType::Never);
        scroll_text.set_child(Some(&text_label));

        let segment_list = ListBox::new();
        segment_list.add_css_class("hermitix-reader-segments");
        segment_list.set_selection_mode(gtk4::SelectionMode::None);
        let scroll_segments = ScrolledWindow::new();
        scroll_segments.set_vexpand(true);
        scroll_segments.set_hexpand(true);
        scroll_segments.set_hscrollbar_policy(gtk4::PolicyType::Never);
        scroll_segments.set_child(Some(&segment_list));
        scroll_segments.set_visible(false);

        let hint = Label::new(None);
        hint.set_halign(Align::Start);
        hint.add_css_class("hermitix-hint");
        hint.set_wrap(true);

        let progress_row = GtkBox::new(Orientation::Horizontal, 8);
        let progress_bar = ProgressBar::new();
        progress_bar.add_css_class("hermitix-reader-progress");
        progress_bar.set_hexpand(true);
        progress_bar.set_show_text(true);
        let progress_label = Label::new(Some("尚未打开"));
        progress_label.set_halign(Align::End);
        progress_label.add_css_class("hermitix-caption");
        progress_row.append(&progress_bar);
        progress_row.append(&progress_label);

        content.append(&chapter_label);
        content.append(&scroll_text);
        content.append(&scroll_segments);
        content.append(&hint);
        content.append(&progress_row);

        // —— 工具栏（默认隐藏；点中段唤出，3s 自动收起）——
        let (
            toolbar,
            prev_button,
            next_button,
            toc_button,
            bookmark_button,
            aa_button,
            tts_button,
            night_button,
            exit_button,
        ) = build_toolbar();

        // —— 目录抽屉 / 书签抽屉 / Aa 面板 / TTS 面板（overlay 单开）——
        let (toc_drawer, toc_list, toc_count_label, toc_close) = build_toc_drawer();
        let (bookmarks_drawer, bookmark_list, bookmark_count_label, bookmark_add, bookmarks_close) =
            build_bookmarks_drawer();
        let initial = Typography::default();
        let (aa_panel, font_spin, line_spin, margin_spin, theme_chips) = build_aa_panel(initial);
        let (
            tts_panel,
            tts_state_label,
            tts_preview_label,
            tts_toggle_button,
            tts_prev_button,
            tts_next_button,
            tts_stop_button,
            rate_spin,
            volume_spin,
        ) = build_tts_panel(TtsConfig::default());
        for panel in [
            &aa_panel,
            &tts_panel,
            &toc_drawer,
            &bookmarks_drawer,
            &toolbar,
        ] {
            panel.set_visible(false);
        }
        aa_panel.set_halign(Align::Center);
        aa_panel.set_valign(Align::End);
        aa_panel.set_margin_bottom(84);
        tts_panel.set_halign(Align::Center);
        tts_panel.set_valign(Align::End);
        tts_panel.set_margin_bottom(84);
        toc_drawer.set_halign(Align::Start);
        bookmarks_drawer.set_halign(Align::End);
        toolbar.set_halign(Align::Center);
        toolbar.set_valign(Align::End);
        toolbar.set_margin_bottom(24);

        let overlay = Overlay::new();
        let main_column = GtkBox::new(Orientation::Vertical, 0);
        main_column.append(&content);
        overlay.set_child(Some(&main_column));
        overlay.add_overlay(&toc_drawer);
        overlay.add_overlay(&bookmarks_drawer);
        overlay.add_overlay(&aa_panel);
        overlay.add_overlay(&tts_panel);
        overlay.add_overlay(&toolbar);
        page.append(&overlay);

        // —— 异步桥通道：sender 存档于页（每请求克隆）；receiver 回合主循环 ——
        let (events_sender, receiver) = async_channel::bounded::<ReaderEvent>(1);

        // 文本字号 CSS 单提供者：build 时安装一次，后续只换字符串。
        let text_css = Rc::new(gtk4::CssProvider::new());
        install_text_provider(&text_css, &initial, context.font_scale);

        let reader = Self {
            page,
            content,
            chapter_label,
            text_label,
            scroll_text,
            segment_list,
            scroll_segments,
            hint,
            progress_bar,
            progress_label,
            toolbar,
            prev_button,
            next_button,
            toc_button,
            bookmark_button,
            aa_button,
            tts_button,
            night_button,
            exit_button,
            toc_drawer,
            toc_list,
            toc_count_label,
            bookmarks_drawer,
            bookmark_list,
            bookmark_count_label,
            aa_panel,
            font_spin,
            line_spin,
            margin_spin,
            theme_chips,
            tts_panel,
            tts_state_label,
            tts_preview_label,
            tts_toggle_button,
            tts_prev_button,
            tts_next_button,
            tts_stop_button,
            rate_spin,
            volume_spin,
            pages: Rc::new(RefCell::new(Vec::new())),
            chapter_starts: Rc::new(RefCell::new(Vec::new())),
            toc: Rc::new(RefCell::new(Vec::new())),
            position: Rc::new(RefCell::new(ReadingPosition {
                book_id: String::new(),
                page: 1,
                total_pages: None,
            })),
            typography: Rc::new(RefCell::new(initial)),
            font_scale: Rc::new(Cell::new(context.font_scale)),
            bookmarks: Rc::new(RefCell::new(Vec::new())),
            segments: Rc::new(RefCell::new(Vec::new())),
            tts_view: Rc::new(RefCell::new(TtsView::default())),
            tts_config: Rc::new(RefCell::new(TtsConfig::default())),
            suppress_knob: Rc::new(Cell::new(false)),
            hide_source: Rc::new(RefCell::new(None)),
            repaginate_source: Rc::new(RefCell::new(None)),
            text_css,
            events_sender,
            context: context.clone(),
        };
        Self::wire(&reader, &toc_close, &bookmark_add, &bookmarks_close);
        reader.apply_theme_class();
        reader.sync_aa_panel();
        reader.render_toc();
        reader.render_bookmarks();
        reader.render_progress();
        reader.sync_tts_panel();

        // 事件回合：每请求一个终态（RT-4 桥同 bounded(1) 纪律：GTK 线程禁
        // 连续 send_blocking 满槽投递——D-C-13 同款互锁坑，冒烟接力走定时器）。
        let page_for_events = reader.clone();
        glib::spawn_future_local(async move {
            while let Ok(event) = receiver.recv().await {
                page_for_events.apply_event(event);
            }
        });
        reader
    }

    /// 信号接线（build 之后 Self 完整，闭包一律克隆页句柄）。
    fn wire(&self, toc_close: &Button, _bookmark_add: &Button, bookmarks_close: &Button) {
        self.hint
            .set_text("打开书籍后开始阅读；点屏幕左右缘翻页，点中段唤出工具栏（3s 自动收起）。");

        let for_prev = self.clone();
        self.prev_button.connect_clicked(move |_| {
            for_prev.turn(PageTurn::Prev);
        });
        let for_next = self.clone();
        self.next_button.connect_clicked(move |_| {
            for_next.turn(PageTurn::Next);
        });
        let for_toc = self.clone();
        self.toc_button.connect_clicked(move |_| {
            for_toc.toggle_panel(ReaderPanel::Toc);
        });
        let for_bookmarks = self.clone();
        self.bookmark_button.connect_clicked(move |_| {
            for_bookmarks.toggle_panel(ReaderPanel::Bookmarks);
        });
        let for_aa = self.clone();
        self.aa_button.connect_clicked(move |_| {
            for_aa.toggle_panel(ReaderPanel::Aa);
        });
        let for_tts = self.clone();
        self.tts_button.connect_clicked(move |_| {
            for_tts.toggle_panel(ReaderPanel::Tts);
        });
        let for_night = self.clone();
        self.night_button.connect_clicked(move |_| {
            for_night.toggle_night();
        });
        let for_exit = self.clone();
        self.exit_button.connect_clicked(move |_| {
            (for_exit.context.on_exit)();
        });
        let for_toc_close = self.clone();
        toc_close.connect_clicked(move |_| {
            for_toc_close.close_panels();
        });
        let for_bookmarks_close = self.clone();
        bookmarks_close.connect_clicked(move |_| {
            for_bookmarks_close.close_panels();
        });
        let for_bookmark_add = self.clone();
        _bookmark_add.connect_clicked(move |_| {
            for_bookmark_add.add_bookmark();
        });

        // Aa 四旋钮（客户端钳制先行；重排防抖后请求 app）。
        let for_font = self.clone();
        self.font_spin.connect_value_changed(move |spin| {
            for_font.on_font_changed(spin.value() as f32);
        });
        let for_line = self.clone();
        self.line_spin.connect_value_changed(move |spin| {
            for_line.on_line_height_changed(spin.value() as f32);
        });
        let for_margin = self.clone();
        self.margin_spin.connect_value_changed(move |spin| {
            for_margin.on_margin_changed(spin.value() as f32);
        });
        // zip 收编（D-UI-02）：chips 与 ALL 同源同长（build 时 ALL.map 生成），
        // zip 截断语义令两表一旦漂移也不越界 panic——比裸索引多一层漂移防护。
        for (chip, theme) in self.theme_chips.iter().zip(ReaderTheme::ALL) {
            let for_chip = self.clone();
            chip.connect_clicked(move |_| {
                for_chip.apply_typography(Typography {
                    theme,
                    ..*for_chip.typography.borrow()
                });
            });
        }

        // TTS 两旋钮（视图态；随 TtsStart 载荷交 app 持久化）。
        let for_rate = self.clone();
        self.rate_spin.connect_value_changed(move |spin| {
            for_rate.on_rate_changed(spin.value() as f32);
        });
        let for_volume = self.clone();
        self.volume_spin.connect_value_changed(move |spin| {
            for_volume.on_volume_changed(spin.value() as f32);
        });
        let for_toggle = self.clone();
        self.tts_toggle_button.connect_clicked(move |_| {
            for_toggle.submit_tts_toggle();
        });
        let for_tts_prev = self.clone();
        self.tts_prev_button.connect_clicked(move |_| {
            for_tts_prev.request(ReaderRequest::TtsPrev);
        });
        let for_tts_next = self.clone();
        self.tts_next_button.connect_clicked(move |_| {
            for_tts_next.request(ReaderRequest::TtsNext);
        });
        let for_tts_stop = self.clone();
        self.tts_stop_button.connect_clicked(move |_| {
            for_tts_stop.request(ReaderRequest::TtsStop);
        });

        // 边缘点击翻页（BOO-13 三输入之一；音量键归 app 层 D-RT-03）。
        let gesture = gtk4::GestureClick::new();
        let content_for_tap = self.content.clone();
        let page_for_tap = self.clone();
        gesture.connect_pressed(move |_, _, x, _| {
            let width = content_for_tap.width().max(0) as f32;
            let ratio = if width > 0.0 { x as f32 / width } else { 0.5 };
            match edge_action(ratio) {
                EdgeAction::Prev => page_for_tap.turn(PageTurn::Prev),
                EdgeAction::Next => page_for_tap.turn(PageTurn::Next),
                EdgeAction::Center => page_for_tap.toggle_toolbar(),
            }
        });
        self.content.add_controller(gesture);

        // 键盘翻页/夜间/跟读/面板（BOO-13 三输入之二；Escape 归壳层窗级）。
        let key = gtk4::EventControllerKey::new();
        key.set_propagation_phase(gtk4::PropagationPhase::Capture);
        let page_for_key = self.clone();
        key.connect_key_pressed(move |_, key, _, _| {
            let handled = match key {
                gdk::Key::Left | gdk::Key::Up | gdk::Key::Page_Up => {
                    page_for_key.turn(PageTurn::Prev);
                    true
                }
                gdk::Key::Right | gdk::Key::Down | gdk::Key::Page_Down | gdk::Key::space => {
                    page_for_key.turn(PageTurn::Next);
                    true
                }
                gdk::Key::n | gdk::Key::N => {
                    page_for_key.toggle_night();
                    true
                }
                gdk::Key::t | gdk::Key::T => {
                    page_for_key.submit_tts_toggle();
                    true
                }
                gdk::Key::a | gdk::Key::A => {
                    page_for_key.toggle_panel(ReaderPanel::Aa);
                    true
                }
                gdk::Key::b | gdk::Key::B => {
                    page_for_key.toggle_panel(ReaderPanel::Bookmarks);
                    true
                }
                gdk::Key::c | gdk::Key::C => {
                    page_for_key.toggle_panel(ReaderPanel::Toc);
                    true
                }
                _ => false,
            };
            if handled {
                glib::Propagation::Stop
            } else {
                glib::Propagation::Proceed
            }
        });
        self.page.add_controller(key);

        // 首帧布局后视口已知：补一次文本度量与重排使能（FM-BOO-12 ≤1s 生效）。
        let page_for_map = self.clone();
        self.page.connect_map(move |_| {
            page_for_map.apply_text_metrics();
        });
    }

    // —— 动作实现 ——

    fn request(&self, request: ReaderRequest) {
        (self.context.on_request)(request, self.events_sender.clone());
    }

    /// 翻页（边界沉默：can_turn 前置；翻页即重建跟读会话——禁跨页续播）。
    fn turn(&self, turn: PageTurn) {
        let current = self.position.borrow().clone();
        if !can_turn(&current, turn) {
            return;
        }
        *self.position.borrow_mut() = turn_page(&current, turn);
        self.tts_view.borrow_mut().reset();
        self.tts_preview_label.set_text("—");
        self.render_current_page();
        self.sync_tts_panel();
        self.request_save_progress();
        self.schedule_hide();
    }

    /// 媒体键分发（批次 RT-6：音量键翻页 + 媒体键 TTS 段导航；媒体键钩子
    /// 回合主循环后经此入口，与方向键/边缘点击同路）。
    ///
    /// - PageNext/PagePrev → `turn`（边界沉默 + 翻页即重置跟读会话禁跨页续播）；
    /// - TtsNext/TtsPrev/TtsStop → `request`（域层 D3 门控：Idle no-op，禁媒体键
    ///   绕过 T 键起播跳首段）；
    /// - TtsToggle → `submit_tts_toggle`（Speaking↔Paused 切换；Idle/Finished
    ///   起播本页，与 T 键完全同语义）。
    pub(crate) fn handle_media_key(&self, action: crate::media_key::MediaKeyAction) {
        use crate::media_key::MediaKeyAction;
        match action {
            MediaKeyAction::PageNext => self.turn(PageTurn::Next),
            MediaKeyAction::PagePrev => self.turn(PageTurn::Prev),
            MediaKeyAction::TtsToggle => self.submit_tts_toggle(),
            MediaKeyAction::TtsStop => self.request(ReaderRequest::TtsStop),
            MediaKeyAction::TtsNext => self.request(ReaderRequest::TtsNext),
            MediaKeyAction::TtsPrev => self.request(ReaderRequest::TtsPrev),
        }
    }

    /// 跳页（书签/目录跳转；越界钳；同点 no-op）。
    fn jump_to_page(&self, page: i64) {
        let mut next = self.position.borrow().clone();
        let target = match next.total_pages {
            Some(total) if total >= 1 => page.clamp(1, total),
            _ => page.max(1),
        };
        if target == next.page {
            return;
        }
        next.page = target;
        *self.position.borrow_mut() = next;
        self.tts_view.borrow_mut().reset();
        self.tts_preview_label.set_text("—");
        self.render_current_page();
        self.sync_tts_panel();
        self.request_save_progress();
    }

    fn go_to_chapter(&self, chapter: usize) {
        if let Some(page) = chapter_first_page(&self.chapter_starts.borrow(), chapter) {
            self.jump_to_page(page);
        }
        self.close_panels();
    }

    fn request_save_progress(&self) {
        let position = self.position.borrow().clone();
        if position.book_id.is_empty() {
            return;
        }
        let percent = page_percent(&position);
        let token = page_position_token(position.page);
        self.request(ReaderRequest::SaveProgress {
            book_id: position.book_id,
            position: token,
            percent,
        });
    }

    fn toggle_toolbar(&self) {
        if self.toolbar.is_visible() {
            self.hide_toolbar_now();
        } else {
            self.show_toolbar();
        }
    }

    fn show_toolbar(&self) {
        self.toolbar.set_visible(true);
        self.schedule_hide();
    }

    fn hide_toolbar_now(&self) {
        remove_pending_source(&self.hide_source);
        self.toolbar.set_visible(false);
    }

    /// 工具栏续期（任何活跃交互重置 3s 计时）。
    fn schedule_hide(&self) {
        remove_pending_source(&self.hide_source);
        let page = self.clone();
        let id = glib::timeout_add_local_once(
            std::time::Duration::from_millis(TOOLBAR_AUTO_HIDE_MS),
            move || {
                page.toolbar.set_visible(false);
            },
        );
        *self.hide_source.borrow_mut() = Some(id);
    }

    /// 面板单开切换（再点目标=收起；点别的=切换）。
    fn toggle_panel(&self, which: ReaderPanel) {
        let target_open = match which {
            ReaderPanel::Toc => self.toc_drawer.is_visible(),
            ReaderPanel::Bookmarks => self.bookmarks_drawer.is_visible(),
            ReaderPanel::Aa => self.aa_panel.is_visible(),
            ReaderPanel::Tts => self.tts_panel.is_visible(),
        };
        self.close_panels();
        if !target_open {
            match which {
                ReaderPanel::Toc => self.toc_drawer.set_visible(true),
                ReaderPanel::Bookmarks => self.bookmarks_drawer.set_visible(true),
                ReaderPanel::Aa => self.aa_panel.set_visible(true),
                ReaderPanel::Tts => self.tts_panel.set_visible(true),
            }
        }
        self.schedule_hide();
    }

    fn close_panels(&self) {
        self.toc_drawer.set_visible(false);
        self.bookmarks_drawer.set_visible(false);
        self.aa_panel.set_visible(false);
        self.tts_panel.set_visible(false);
    }

    // —— 排版四旋钮（视图态本地化；D-RT-02）——

    fn on_font_changed(&self, value: f32) {
        if self.suppress_knob.get() {
            return;
        }
        let next = normalize_typography(Typography {
            font_size: value,
            ..*self.typography.borrow()
        });
        self.apply_typography(next);
    }

    fn on_line_height_changed(&self, value: f32) {
        if self.suppress_knob.get() {
            return;
        }
        let next = normalize_typography(Typography {
            line_height: value,
            ..*self.typography.borrow()
        });
        self.apply_typography(next);
    }

    fn on_margin_changed(&self, value: f32) {
        if self.suppress_knob.get() {
            return;
        }
        let next = normalize_typography(Typography {
            margin: value,
            ..*self.typography.borrow()
        });
        self.apply_typography(next);
    }

    fn apply_typography(&self, next: Typography) {
        *self.typography.borrow_mut() = next;
        self.apply_theme_class();
        self.apply_text_metrics();
        self.sync_aa_panel();
        self.schedule_repaginate();
    }

    fn toggle_night(&self) {
        let current = self.typography.borrow().theme;
        let next = normalize_typography(Typography {
            theme: night_toggle(current),
            ..*self.typography.borrow()
        });
        self.apply_typography(next);
        if next.theme == ReaderTheme::Dark {
            self.hint.set_text("已切换夜间（深色）主题");
        } else {
            self.hint.set_text("已退出夜间主题");
        }
    }

    fn apply_theme_class(&self) {
        for class in [
            "hermitix-reader-light",
            "hermitix-reader-dark",
            "hermitix-reader-sepia",
        ] {
            self.content.remove_css_class(class);
        }
        let class = match self.typography.borrow().theme {
            ReaderTheme::Light => "hermitix-reader-light",
            ReaderTheme::Dark => "hermitix-reader-dark",
            ReaderTheme::Sepia => "hermitix-reader-sepia",
        };
        self.content.add_css_class(class);
    }

    /// 文本度量（字号 CSS + 边距knob 的像素边）；行距 knob 进 CSS 供真实
    /// 排版接入后生效（P-BOO-12：v1 字符估算不渲染行距，只影响分页预算）。
    fn apply_text_metrics(&self) {
        let t = *self.typography.borrow();
        let px = effective_font_size(&t, self.font_scale.get());
        self.text_css.load_from_string(&format!(
            ".hermitix-reader-text {{ font-size: {px}px; line-height: {}; }}",
            t.line_height
        ));
        let width = self.scroll_text.width().max(0);
        let margin_px = ((t.margin * width as f32).round() as i32).max(0);
        self.text_label.set_margin_start(margin_px);
        self.text_label.set_margin_end(margin_px);
        self.segment_list.set_margin_start(margin_px);
        self.segment_list.set_margin_end(margin_px);
    }

    fn sync_aa_panel(&self) {
        let t = *self.typography.borrow();
        self.suppress_knob.set(true);
        self.font_spin.set_value(t.font_size as f64);
        self.line_spin.set_value(t.line_height as f64);
        self.margin_spin.set_value(t.margin as f64);
        self.suppress_knob.set(false);
        for (chip, theme) in self.theme_chips.iter().zip(ReaderTheme::ALL) {
            if theme == t.theme {
                chip.add_css_class("active");
            } else {
                chip.remove_css_class("active");
            }
        }
    }

    fn schedule_repaginate(&self) {
        remove_pending_source(&self.repaginate_source);
        let page = self.clone();
        let id = glib::timeout_add_local_once(
            std::time::Duration::from_millis(REPAGINATE_DEBOUNCE_MS),
            move || {
                page.send_repaginate();
            },
        );
        *self.repaginate_source.borrow_mut() = Some(id);
    }

    fn send_repaginate(&self) {
        let book_id = self.position.borrow().book_id.clone();
        if book_id.is_empty() {
            return;
        }
        let width = self.scroll_text.width().max(0) as f32;
        let height = self.scroll_text.height().max(0) as f32;
        if width < 1.0 || height < 1.0 {
            // 未布局（视口未探测）：不发明尺寸，等 map 后由用户下次交互补发。
            return;
        }
        self.request(ReaderRequest::Repaginate {
            book_id,
            typography: *self.typography.borrow(),
            font_scale: self.font_scale.get(),
            viewport: Viewport {
                width_px: width,
                height_px: height,
            },
        });
    }

    // —— TTS 跟读面板（BOO-14 播放非生成：出声归 app 侧）——

    fn on_rate_changed(&self, value: f32) {
        if self.suppress_knob.get() {
            return;
        }
        *self.tts_config.borrow_mut() = normalize_config(TtsConfig {
            rate: value,
            ..*self.tts_config.borrow()
        });
    }

    fn on_volume_changed(&self, value: f32) {
        if self.suppress_knob.get() {
            return;
        }
        *self.tts_config.borrow_mut() = normalize_config(TtsConfig {
            volume: value,
            ..*self.tts_config.borrow()
        });
    }

    fn submit_tts_toggle(&self) {
        match self.tts_view.borrow().state {
            ReaderTtsState::Speaking => self.request(ReaderRequest::TtsPause),
            ReaderTtsState::Paused => self.request(ReaderRequest::TtsResume),
            ReaderTtsState::Idle | ReaderTtsState::Finished => {
                if self.segments.borrow().is_empty() {
                    self.hint.set_text("本页无可朗读文本");
                    return;
                }
                self.request(ReaderRequest::TtsStart {
                    page_text: self.page_text(),
                    config: *self.tts_config.borrow(),
                });
            }
        }
    }

    // —— 书签抽屉（本地累积；属主键由上下文携带）——

    fn add_bookmark(&self) {
        if current_user_id(&self.context.user_id).is_none() {
            self.hint.set_text("未登录：书签属主不可判定，请先登录");
            return;
        }
        let position = self.position.borrow().clone();
        if position.book_id.is_empty() {
            self.hint.set_text("尚未打开书籍");
            return;
        }
        self.request(ReaderRequest::AddBookmark {
            book_id: position.book_id,
            position: page_position_token(position.page),
        });
    }

    fn remove_bookmark_at(&self, index: usize) {
        if let Some(row) = self.bookmarks.borrow().get(index) {
            self.request(ReaderRequest::RemoveBookmark { id: row.id.clone() });
        }
    }

    fn jump_bookmark_at(&self, index: usize) {
        let row = self.bookmarks.borrow().get(index).cloned();
        let Some(row) = row else {
            return;
        };
        match row.position.as_deref().and_then(parse_page_position) {
            Some(page) => self.jump_to_page(page),
            None => self.hint.set_text("该书签位置为不透明串，不可解析为页号"),
        }
    }

    // —— 渲染 ——

    fn apply_event(&self, event: ReaderEvent) {
        match event {
            ReaderEvent::Loaded(book) => {
                let total = book.pages.len() as i64;
                *self.pages.borrow_mut() = book.pages;
                *self.chapter_starts.borrow_mut() = book.chapter_starts;
                *self.toc.borrow_mut() = book.toc;
                *self.position.borrow_mut() = book.position;
                *self.typography.borrow_mut() = book.typography;
                *self.bookmarks.borrow_mut() = book.bookmarks;
                // 段边界纪律：切书重建跟读会话（禁跨书/跨页续播）。
                self.tts_view.borrow_mut().reset();
                self.tts_preview_label.set_text("—");
                let title_line = match book.author.as_deref() {
                    Some(author) if !author.trim().is_empty() => {
                        format!("《{}》· {}", book.title, author)
                    }
                    _ => format!("《{}》", book.title),
                };
                self.hint
                    .set_text(&format!("已打开：{title_line}（共 {total} 页）"));
                self.apply_theme_class();
                self.sync_aa_panel();
                self.render_toc();
                self.render_bookmarks();
                self.render_current_page();
                self.sync_tts_panel();
                // 首排补发：开书时视口未布局——Loaded 携空页表（不发明尺寸），
                // 布局已知后补一次防抖重排回填真页表（FM-BOO-12 位置保持；
                // 未开书/smoke 注入态 book_id 空时 send_repaginate 内部短路）。
                self.schedule_repaginate();
            }
            ReaderEvent::LayoutChanged {
                pages,
                chapter_starts,
                position,
            } => {
                *self.pages.borrow_mut() = pages;
                *self.chapter_starts.borrow_mut() = chapter_starts;
                *self.position.borrow_mut() = position.clone();
                self.tts_view.borrow_mut().reset();
                self.tts_preview_label.set_text("—");
                self.render_current_page();
                self.sync_tts_panel();
                self.hint
                    .set_text(&format!("排版已生效（位置保持在第 {} 页）", position.page));
            }
            ReaderEvent::ProgressSaved { .. } => {
                // 本地视图态早已推进；回执不刷反馈（防每翻一页一行噪）。
            }
            ReaderEvent::BookmarksChanged { bookmarks } => {
                *self.bookmarks.borrow_mut() = bookmarks;
                self.render_bookmarks();
                self.hint.set_text("书签已更新");
            }
            ReaderEvent::TtsStateChanged {
                state,
                segment_index,
                segment_count,
                current_segment,
            } => {
                *self.tts_view.borrow_mut() = TtsView {
                    state,
                    segment_index,
                    segment_count,
                };
                self.tts_preview_label
                    .set_text(current_segment.as_deref().unwrap_or("—"));
                self.render_segments();
                self.sync_tts_panel();
            }
            ReaderEvent::Failed { request, message } => {
                self.hint.set_text(&reader_feedback(&request, &message));
            }
        }
    }

    fn render_current_page(&self) {
        let position = self.position.borrow().clone();
        // 借用域收窄为块：克隆出 owned 文本/章题，禁持 Ref 调用其余渲染。
        let (text, chapter) = {
            let pages = self.pages.borrow();
            let index = (position.page.max(1) as usize).saturating_sub(1);
            match pages.get(index) {
                Some(view) => (view.text.clone(), format!("第 {} 章", view.chapter + 1)),
                None => (String::new(), "—".to_string()),
            }
        };
        self.text_label.set_text(&text);
        self.chapter_label.set_text(&chapter);
        *self.segments.borrow_mut() = split_segments(&text);
        self.render_segments();
        self.render_progress();
        self.apply_text_metrics();
    }

    /// 段表渲染（跟读态=段列表+高亮；Idle=整页文本）。
    fn render_segments(&self) {
        clear_list(&self.segment_list);
        let view = *self.tts_view.borrow();
        if view.state == ReaderTtsState::Idle {
            self.scroll_segments.set_visible(false);
            self.scroll_text.set_visible(true);
            return;
        }
        self.scroll_text.set_visible(false);
        self.scroll_segments.set_visible(true);
        let segments = self.segments.borrow().clone();
        for (index, segment) in segments.iter().enumerate() {
            let label = Label::new(Some(segment));
            label.add_css_class("hermitix-reader-text");
            label.set_wrap(true);
            label.set_xalign(0.0);
            label.set_halign(Align::Start);
            if view.state == ReaderTtsState::Speaking && index == view.segment_index {
                label.add_css_class("hermitix-reader-highlight");
            }
            let row = ListBoxRow::new();
            row.set_selectable(false);
            row.set_child(Some(&label));
            self.segment_list.append(&row);
        }
    }

    fn render_progress(&self) {
        let position = self.position.borrow().clone();
        let percent = page_percent(&position);
        self.progress_bar.set_fraction(percent as f64 / 100.0);
        self.progress_bar.set_text(Some(&format!("{percent}%")));
        self.progress_label.set_text(&format_progress_line(
            position.page,
            position.total_pages,
            percent,
        ));
    }

    fn render_toc(&self) {
        clear_list(&self.toc_list);
        let toc = self.toc.borrow().clone();
        for entry in toc.iter() {
            let item = GtkBox::new(Orientation::Horizontal, 8);
            item.set_margin_start(8);
            item.set_margin_end(8);
            item.set_margin_top(4);
            item.set_margin_bottom(4);
            let label = Label::new(Some(&entry.label));
            label.set_halign(Align::Start);
            label.set_hexpand(true);
            label.add_css_class("hermitix-body");
            let chapter = Label::new(Some(&format!("第 {} 章", entry.chapter + 1)));
            chapter.set_halign(Align::End);
            chapter.add_css_class("hermitix-caption");
            item.append(&label);
            item.append(&chapter);
            let gesture = gtk4::GestureClick::new();
            let page_for_click = self.clone();
            let chapter_index = entry.chapter;
            gesture.connect_pressed(move |_, _, _, _| {
                page_for_click.go_to_chapter(chapter_index);
            });
            item.add_controller(gesture);
            let row = ListBoxRow::new();
            row.set_selectable(false);
            row.set_child(Some(&item));
            self.toc_list.append(&row);
        }
        self.toc_count_label.set_text(&if toc.is_empty() {
            "本书无目录".to_string()
        } else {
            format!("共 {} 项目录", toc.len())
        });
    }

    fn render_bookmarks(&self) {
        clear_list(&self.bookmark_list);
        let rows = self.bookmarks.borrow().clone();
        for (index, row_data) in rows.iter().enumerate() {
            let item = GtkBox::new(Orientation::Horizontal, 6);
            item.set_margin_start(8);
            item.set_margin_end(8);
            item.set_margin_top(4);
            item.set_margin_bottom(4);
            let label = Label::new(Some(&bookmark_line(row_data)));
            label.set_halign(Align::Start);
            label.set_hexpand(true);
            label.set_wrap(true);
            label.add_css_class("hermitix-body");
            let jump = Button::with_label("跳转");
            jump.add_css_class("hermitix-chip");
            let remove = Button::with_label("删除");
            remove.add_css_class("hermitix-chip");
            let page_for_jump = self.clone();
            jump.connect_clicked(move |_| {
                page_for_jump.jump_bookmark_at(index);
            });
            let page_for_remove = self.clone();
            remove.connect_clicked(move |_| {
                page_for_remove.remove_bookmark_at(index);
            });
            item.append(&label);
            item.append(&jump);
            item.append(&remove);
            let row = ListBoxRow::new();
            row.set_selectable(false);
            row.set_child(Some(&item));
            self.bookmark_list.append(&row);
        }
        self.bookmark_count_label.set_text(&if rows.is_empty() {
            "暂无书签（阅读中点「书签」添加）".to_string()
        } else {
            format!("共 {} 枚书签", rows.len())
        });
    }

    fn sync_tts_panel(&self) {
        let view = *self.tts_view.borrow();
        self.tts_state_label.set_text(&format_tts_line(
            view.state,
            view.segment_index,
            view.segment_count,
        ));
        let (label, toggle_sensitive, prev_sensitive, next_sensitive, stop_sensitive) =
            match view.state {
                ReaderTtsState::Idle => ("起播", true, false, false, false),
                ReaderTtsState::Speaking => ("暂停", true, true, true, true),
                ReaderTtsState::Paused => ("恢复", true, true, true, true),
                ReaderTtsState::Finished => ("重播", true, true, true, true),
            };
        self.tts_toggle_button.set_label(label);
        self.tts_toggle_button.set_sensitive(toggle_sensitive);
        self.tts_prev_button.set_sensitive(prev_sensitive);
        self.tts_next_button.set_sensitive(next_sensitive);
        self.tts_stop_button.set_sensitive(stop_sensitive);
        let config = *self.tts_config.borrow();
        self.suppress_knob.set(true);
        self.rate_spin.set_value(config.rate as f64);
        self.volume_spin.set_value(config.volume as f64);
        self.suppress_knob.set(false);
    }

    // —— 冒烟/测试钩子（无桥环境驱动页面状态机；生产事件只从 ReaderEvent 来）——

    /// 冒烟注入：模拟一次 Loaded（绕过桥，直接渲染）。
    pub fn inject_loaded(&self, book: LoadedBook) {
        self.apply_event(ReaderEvent::Loaded(book));
    }

    /// 冒烟注入：跟读态回传（app 桥轮询 SpeechOutput 后的回合形态）。
    pub fn inject_tts_state(
        &self,
        state: ReaderTtsState,
        segment_index: usize,
        segment_count: usize,
        current_segment: Option<String>,
    ) {
        self.apply_event(ReaderEvent::TtsStateChanged {
            state,
            segment_index,
            segment_count,
            current_segment,
        });
    }

    pub fn feedback_text(&self) -> String {
        self.hint.text().to_string()
    }

    pub fn page_text(&self) -> String {
        self.text_label.text().to_string()
    }

    pub fn page_number(&self) -> i64 {
        self.position.borrow().page
    }

    pub fn total_pages(&self) -> Option<i64> {
        self.position.borrow().total_pages
    }

    pub fn progress_fraction(&self) -> f64 {
        self.progress_bar.fraction()
    }

    pub fn progress_line(&self) -> String {
        self.progress_label.text().to_string()
    }

    pub fn toolbar_visible(&self) -> bool {
        self.toolbar.is_visible()
    }

    /// 模拟屏幕点击（归一 x：0=左缘翻上页 / 1=右缘翻下页 / 0.5=唤工具栏）。
    pub fn simulate_tap(&self, x_ratio: f32) {
        match edge_action(x_ratio) {
            EdgeAction::Prev => self.turn(PageTurn::Prev),
            EdgeAction::Next => self.turn(PageTurn::Next),
            EdgeAction::Center => self.toggle_toolbar(),
        }
    }

    pub fn activate_prev(&self) {
        self.prev_button.emit_clicked();
    }

    pub fn activate_next(&self) {
        self.next_button.emit_clicked();
    }

    pub fn activate_night(&self) {
        self.night_button.emit_clicked();
    }

    pub fn current_theme(&self) -> ReaderTheme {
        self.typography.borrow().theme
    }

    pub fn aa_open(&self) -> bool {
        self.aa_panel.is_visible()
    }

    pub fn toc_open(&self) -> bool {
        self.toc_drawer.is_visible()
    }

    pub fn bookmarks_open(&self) -> bool {
        self.bookmarks_drawer.is_visible()
    }

    pub fn tts_panel_open(&self) -> bool {
        self.tts_panel.is_visible()
    }

    pub fn activate_aa(&self) {
        self.aa_button.emit_clicked();
    }

    pub fn activate_toc(&self) {
        self.toc_button.emit_clicked();
    }

    pub fn activate_bookmarks(&self) {
        self.bookmark_button.emit_clicked();
    }

    pub fn activate_tts_panel(&self) {
        self.tts_button.emit_clicked();
    }

    /// 冒烟设字号（走真旋钮路径：set_value → value_changed → 钳制生效）。
    pub fn set_font_size(&self, px: f32) {
        self.font_spin.set_value(px as f64);
    }

    pub fn set_line_height(&self, value: f32) {
        self.line_spin.set_value(value as f64);
    }

    pub fn set_margin(&self, ratio: f32) {
        self.margin_spin.set_value(ratio as f64);
    }

    pub fn typography_snapshot(&self) -> Typography {
        *self.typography.borrow()
    }

    pub fn effective_font_px(&self) -> f32 {
        effective_font_size(&self.typography.borrow(), self.font_scale.get())
    }

    /// 阅读页当期全局字号档（外观四档 0.9/1.0/1.25/1.5；构期快照 + P-RT-20
    /// 起运行期同步：壳层外观变更经 `set_font_scale` 推达本页并触发布局重排）。
    pub fn font_scale_value(&self) -> f32 {
        self.font_scale.get()
    }

    /// P-RT-20：运行期全局字号档同步（壳层外观设置变更 → 本口 → Cell 更新 +
    /// 文本度量 CSS 重载 + 防抖重排请求）。构期快照在「登录/外观变更发生在壳层
    /// 构造之后」的场景永久失效（D-RT-14 同族教训：静态快照须让位运行期推达），
    /// 本口即运行期推达收口。同值空转；无效输入（非正/非有限）保守不动现有排版
    /// （域源为编译期闭集，无效档不可达，禁发明默认值兜底）。
    pub fn set_font_scale(&self, font_scale: f32) {
        if !font_scale.is_finite() || font_scale <= 0.0 {
            return;
        }
        if self.font_scale.get() == font_scale {
            return;
        }
        self.font_scale.set(font_scale);
        self.apply_text_metrics();
        self.schedule_repaginate();
    }

    pub fn activate_tts_toggle(&self) {
        self.tts_toggle_button.emit_clicked();
    }

    pub fn activate_tts_prev(&self) {
        self.tts_prev_button.emit_clicked();
    }

    pub fn activate_tts_next(&self) {
        self.tts_next_button.emit_clicked();
    }

    pub fn activate_tts_stop(&self) {
        self.tts_stop_button.emit_clicked();
    }

    pub fn tts_state(&self) -> ReaderTtsState {
        self.tts_view.borrow().state
    }

    /// 跟读高亮索引（仅 Speaking 态有值——UI 高亮唯一依据）。
    pub fn tts_highlight(&self) -> Option<usize> {
        let view = *self.tts_view.borrow();
        (view.state == ReaderTtsState::Speaking).then_some(view.segment_index)
    }

    pub fn tts_segment_count(&self) -> usize {
        self.tts_view.borrow().segment_count
    }

    pub fn tts_toggle_label(&self) -> String {
        self.tts_toggle_button
            .label()
            .map(|label| label.to_string())
            .unwrap_or_default()
    }

    pub fn tts_preview_text(&self) -> String {
        self.tts_preview_label.text().to_string()
    }

    pub fn toc_count(&self) -> usize {
        count_children(&self.toc_list)
    }

    pub fn activate_toc_row(&self, index: usize) {
        let entry = self.toc.borrow().get(index).cloned();
        if let Some(entry) = entry {
            self.go_to_chapter(entry.chapter);
        }
    }

    pub fn bookmark_count(&self) -> usize {
        count_children(&self.bookmark_list)
    }

    pub fn activate_bookmark_add(&self) {
        self.add_bookmark();
    }

    pub fn activate_bookmark_jump(&self, index: usize) {
        self.jump_bookmark_at(index);
    }

    pub fn activate_bookmark_remove(&self, index: usize) {
        self.remove_bookmark_at(index);
    }

    /// 冒烟打开发书请求（app 桥 presign+download+解析；无桥=显式失败）。
    pub fn activate_open_book(&self, book_id: &str) {
        self.request(ReaderRequest::OpenBook {
            book_id: book_id.to_string(),
        });
    }

    /// 冒烟注入：媒体键动作（真钩子只进 Windows 输入链路且出声不可见于同步
    /// 断言；冒烟直渲分发语义——同 activate_* 定位）。
    pub fn inject_media_key(&self, action: crate::media_key::MediaKeyAction) {
        self.handle_media_key(action);
    }
}

/// 阅读文本字号 CSS 安装（单提供者实例：build 装一次，后续只换字符串；
/// 显示未就绪时保留下次安装机会——同 ThemeController 口径）。
fn install_text_provider(css: &gtk4::CssProvider, t: &Typography, font_scale: f32) {
    let px = effective_font_size(t, font_scale);
    css.load_from_string(&format!(
        ".hermitix-reader-text {{ font-size: {px}px; line-height: {}; }}",
        t.line_height
    ));
    if let Some(display) = gtk4::gdk::Display::default() {
        gtk4::style_context_add_provider_for_display(
            &display,
            css,
            gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION + 1,
        );
    }
}

// ====== 面板工厂（build 前的自由函数，保 build 线性可读） ======

fn build_toolbar() -> (
    GtkBox,
    Button,
    Button,
    Button,
    Button,
    Button,
    Button,
    Button,
    Button,
) {
    let toolbar = GtkBox::new(Orientation::Horizontal, 6);
    toolbar.add_css_class("hermitix-reader-chrome");
    let make = |label: &str| {
        let button = Button::with_label(label);
        button.add_css_class("hermitix-chip");
        button
    };
    let prev_button = make("上一页");
    let next_button = make("下一页");
    let toc_button = make("目录");
    let bookmark_button = make("书签");
    let aa_button = make("排版");
    let tts_button = make("朗读");
    let night_button = make("夜间");
    let exit_button = make("退出");
    for button in [
        &prev_button,
        &next_button,
        &toc_button,
        &bookmark_button,
        &aa_button,
        &tts_button,
        &night_button,
        &exit_button,
    ] {
        toolbar.append(button);
    }
    (
        toolbar,
        prev_button,
        next_button,
        toc_button,
        bookmark_button,
        aa_button,
        tts_button,
        night_button,
        exit_button,
    )
}

/// 抽屉头（标题 + 动作键 + 收起；显式回传动作键与收起键，免末位子件脆取）。
fn drawer_header(title: &str, action: Option<&str>) -> (GtkBox, Label, Option<Button>, Button) {
    let head = GtkBox::new(Orientation::Horizontal, 8);
    let title_label = Label::new(Some(title));
    title_label.set_halign(Align::Start);
    title_label.add_css_class("hermitix-section-title");
    title_label.set_hexpand(true);
    head.append(&title_label);
    let action_button = action.map(|label| {
        let button = Button::with_label(label);
        button.add_css_class("hermitix-chip");
        head.append(&button);
        button
    });
    let close = Button::with_label("收起");
    close.add_css_class("hermitix-chip");
    head.append(&close);
    (head, title_label, action_button, close)
}

fn build_toc_drawer() -> (GtkBox, ListBox, Label, Button) {
    let drawer = GtkBox::new(Orientation::Vertical, 8);
    drawer.add_css_class("hermitix-reader-drawer");
    drawer.set_width_request(280);
    drawer.set_valign(Align::Fill);
    let (head, _title, _action, close) = drawer_header("目录", None);
    let count = Label::new(Some("尚未打开"));
    count.set_halign(Align::Start);
    count.add_css_class("hermitix-caption");
    let scroll = ScrolledWindow::new();
    scroll.set_vexpand(true);
    scroll.set_hscrollbar_policy(gtk4::PolicyType::Never);
    let list = ListBox::new();
    list.add_css_class("hermitix-list");
    scroll.set_child(Some(&list));
    drawer.append(&head);
    drawer.append(&count);
    drawer.append(&scroll);
    (drawer, list, count, close)
}

fn build_bookmarks_drawer() -> (GtkBox, ListBox, Label, Button, Button) {
    let drawer = GtkBox::new(Orientation::Vertical, 8);
    drawer.add_css_class("hermitix-reader-drawer");
    drawer.set_width_request(320);
    drawer.set_valign(Align::Fill);
    let (head, _title, action, close) = drawer_header("书签", Some("添加"));
    let add = action.expect("书签抽屉头应带添加键");
    let count = Label::new(Some("尚未打开"));
    count.set_halign(Align::Start);
    count.add_css_class("hermitix-caption");
    let scroll = ScrolledWindow::new();
    scroll.set_vexpand(true);
    scroll.set_hscrollbar_policy(gtk4::PolicyType::Never);
    let list = ListBox::new();
    list.add_css_class("hermitix-list");
    scroll.set_child(Some(&list));
    drawer.append(&head);
    drawer.append(&count);
    drawer.append(&scroll);
    (drawer, list, count, add, close)
}

fn build_aa_panel(t: Typography) -> (GtkBox, SpinButton, SpinButton, SpinButton, [Button; 3]) {
    let panel = GtkBox::new(Orientation::Vertical, 10);
    panel.add_css_class("hermitix-reader-panel");
    panel.set_width_request(320);
    let title = Label::new(Some("排版（Aa）"));
    title.set_halign(Align::Start);
    title.add_css_class("hermitix-section-title");
    panel.append(&title);

    // 旋钮行工厂：标签 + SpinButton（adjustment 持有区间/步长；digits 定展示精度）。
    let knob_row = |label: &str, adjustment: &Adjustment, digits: u32| -> (GtkBox, SpinButton) {
        let row = GtkBox::new(Orientation::Horizontal, 8);
        let name = Label::new(Some(label));
        name.set_halign(Align::Start);
        name.set_width_request(48);
        let spin = SpinButton::new(Some(adjustment), 1.0, digits);
        spin.set_hexpand(true);
        row.append(&name);
        row.append(&spin);
        (row, spin)
    };
    let font_adjustment = Adjustment::new(
        t.font_size as f64,
        FONT_SIZE_MIN as f64,
        FONT_SIZE_MAX as f64,
        1.0,
        4.0,
        0.0,
    );
    let (font_row, font_spin) = knob_row("字号", &font_adjustment, 0);
    panel.append(&font_row);
    let line_adjustment = Adjustment::new(
        t.line_height as f64,
        LINE_HEIGHT_MIN as f64,
        LINE_HEIGHT_MAX as f64,
        0.1,
        0.5,
        0.0,
    );
    let (line_row, line_spin) = knob_row("行距", &line_adjustment, 1);
    panel.append(&line_row);
    let margin_adjustment = Adjustment::new(
        t.margin as f64,
        MARGIN_MIN as f64,
        MARGIN_MAX as f64,
        0.05,
        0.1,
        0.0,
    );
    let (margin_row, margin_spin) = knob_row("边距", &margin_adjustment, 2);
    panel.append(&margin_row);

    let theme_row = GtkBox::new(Orientation::Horizontal, 8);
    let theme_label = Label::new(Some("主题"));
    theme_label.set_halign(Align::Start);
    theme_label.set_width_request(48);
    theme_row.append(&theme_label);
    let theme_chips: [Button; 3] = ReaderTheme::ALL.map(|theme| {
        let chip = Button::with_label(theme.label());
        chip.add_css_class("hermitix-chip");
        chip
    });
    for chip in &theme_chips {
        theme_row.append(chip);
    }
    panel.append(&theme_row);
    (panel, font_spin, line_spin, margin_spin, theme_chips)
}

fn build_tts_panel(
    config: TtsConfig,
) -> (
    GtkBox,
    Label,
    Label,
    Button,
    Button,
    Button,
    Button,
    SpinButton,
    SpinButton,
) {
    let panel = GtkBox::new(Orientation::Vertical, 10);
    panel.add_css_class("hermitix-reader-panel");
    panel.set_width_request(360);
    let title = Label::new(Some("朗读（T）"));
    title.set_halign(Align::Start);
    title.add_css_class("hermitix-section-title");
    panel.append(&title);

    let state_label = Label::new(Some("跟读未开始"));
    state_label.set_halign(Align::Start);
    state_label.add_css_class("hermitix-body");
    panel.append(&state_label);

    let preview_label = Label::new(Some("—"));
    preview_label.set_halign(Align::Start);
    preview_label.set_wrap(true);
    preview_label.add_css_class("hermitix-caption");
    panel.append(&preview_label);

    let buttons_row = GtkBox::new(Orientation::Horizontal, 8);
    let tts_toggle_button = Button::with_label("起播");
    tts_toggle_button.add_css_class("hermitix-btn");
    let tts_prev_button = Button::with_label("上一段");
    tts_prev_button.add_css_class("hermitix-chip");
    let tts_next_button = Button::with_label("下一段");
    tts_next_button.add_css_class("hermitix-chip");
    let tts_stop_button = Button::with_label("停止");
    tts_stop_button.add_css_class("hermitix-chip");
    for button in [
        &tts_toggle_button,
        &tts_prev_button,
        &tts_next_button,
        &tts_stop_button,
    ] {
        buttons_row.append(button);
    }
    panel.append(&buttons_row);

    let rate_adjustment = Adjustment::new(config.rate as f64, 0.5, 2.0, 0.1, 0.5, 0.0);
    let rate_spin = SpinButton::new(Some(&rate_adjustment), 1.0, 1);
    let rate_row = GtkBox::new(Orientation::Horizontal, 8);
    let rate_label = Label::new(Some("语速"));
    rate_label.set_halign(Align::Start);
    rate_label.set_width_request(48);
    rate_row.append(&rate_label);
    rate_row.append(&rate_spin);
    panel.append(&rate_row);

    let volume_adjustment = Adjustment::new(config.volume as f64, 0.0, 1.0, 0.1, 0.2, 0.0);
    let volume_spin = SpinButton::new(Some(&volume_adjustment), 1.0, 1);
    let volume_row = GtkBox::new(Orientation::Horizontal, 8);
    let volume_label = Label::new(Some("音量"));
    volume_label.set_halign(Align::Start);
    volume_label.set_width_request(48);
    volume_row.append(&volume_label);
    volume_row.append(&volume_spin);
    panel.append(&volume_row);

    (
        panel,
        state_label,
        preview_label,
        tts_toggle_button,
        tts_prev_button,
        tts_next_button,
        tts_stop_button,
        rate_spin,
        volume_spin,
    )
}

// ====== 通用列表助手（media.rs 同款：边遍历边摘除 / 计数 / 第 N 子件） ======

fn clear_list(list: &ListBox) {
    let mut child = list.first_child();
    while let Some(widget) = child {
        let next = widget.next_sibling();
        list.remove(&widget);
        child = next;
    }
}

fn count_children(list: &ListBox) -> usize {
    let mut count = 0;
    let mut child = list.first_child();
    while let Some(widget) = child {
        count += 1;
        child = widget.next_sibling();
    }
    count
}

// ====== 纯函数单测（镜像族双跑：判据与 hermitix-book 同源） ======

#[cfg(test)]
mod tests {
    use super::*;

    fn pos(page: i64, total: Option<i64>) -> ReadingPosition {
        ReadingPosition {
            book_id: "b1".into(),
            page,
            total_pages: total,
        }
    }

    fn sample_bookmark(kind: &str, position: Option<&str>, note: Option<&str>) -> BookmarkRow {
        BookmarkRow {
            id: "m1".into(),
            book_id: "b1".into(),
            kind: kind.into(),
            position: position.map(str::to_string),
            note: note.map(str::to_string),
            color: None,
            updated_at: None,
        }
    }

    // ====== user_id cell 族（RT-4 D-RT-14） ======

    #[test]
    fn current_user_id_reflects_live_cell_writes() {
        let cell: UserIdCell = Arc::new(Mutex::new(None));
        // 未登录 gate：None → 书签禁用态（原 is_none() 快照语义）
        assert_eq!(current_user_id(&cell), None);
        // 登录成功写（session 桥 login_via_server 路径同形态）
        *cell.lock().unwrap() = Some("u-42".to_string());
        assert_eq!(current_user_id(&cell).as_deref(), Some("u-42"));
        // 登出清空 → gate 回落
        *cell.lock().unwrap() = None;
        assert_eq!(current_user_id(&cell), None);
    }

    // ====== 主题闭集族 ======

    #[test]
    fn reader_theme_closed_set_labels_and_parse() {
        // 闭集序 + 中文标签 + 机器值（持久化/请求载荷同 as_str）。
        assert_eq!(ReaderTheme::ALL.len(), 3);
        assert_eq!(ReaderTheme::Light.label(), "浅色");
        assert_eq!(ReaderTheme::Dark.label(), "深色");
        assert_eq!(ReaderTheme::Sepia.label(), "护眼");
        assert_eq!(ReaderTheme::Light.as_str(), "light");
        assert_eq!(ReaderTheme::Dark.as_str(), "dark");
        assert_eq!(ReaderTheme::Sepia.as_str(), "sepia");
        // 解析：大小写/空白归一；未知 → None（禁兜底默认假值）。
        assert_eq!(ReaderTheme::parse("DARK"), Some(ReaderTheme::Dark));
        assert_eq!(ReaderTheme::parse(" Sepia "), Some(ReaderTheme::Sepia));
        assert_eq!(ReaderTheme::parse("blue"), None);
        assert_eq!(ReaderTheme::parse(""), None);
        // 枚举缺省=Light（域 #[default] 同）；Sepia 是 Typography 缺省主题，
        // 二者不同物（D-RT-01 镜像纪律：判据逐项对齐，不混谈）。
        assert_eq!(ReaderTheme::default(), ReaderTheme::Light);
    }

    // ====== 排版四旋钮族 ======

    #[test]
    fn typography_default_matches_domain() {
        let d = Typography::default();
        assert_eq!(
            (d.font_size, d.line_height, d.margin, d.theme),
            (16.0, 1.6, 0.1, ReaderTheme::Sepia),
            "缺省与 config.example.toml [book] 同源（D-RT-01 镜像）"
        );
        // 钳制区间钉死（05 §368 四旋钮）。
        assert_eq!(
            (
                FONT_SIZE_MIN,
                FONT_SIZE_MAX,
                LINE_HEIGHT_MIN,
                LINE_HEIGHT_MAX,
                MARGIN_MIN,
                MARGIN_MAX,
            ),
            (12.0, 32.0, 1.2, 2.0, 0.0, 0.25)
        );
    }

    #[test]
    fn normalize_typography_clamps_and_falls_back() {
        let clamped = normalize_typography(Typography {
            font_size: 99.0,
            line_height: 0.1,
            margin: 9.0,
            theme: ReaderTheme::Light,
        });
        assert_eq!(
            (clamped.font_size, clamped.line_height, clamped.margin),
            (32.0, 1.2, 0.25),
            "越界夹区间"
        );
        assert_eq!(
            clamped.theme,
            ReaderTheme::Light,
            "theme 不在 normalize 范围"
        );
        let nan = normalize_typography(Typography {
            font_size: f32::NAN,
            line_height: f32::INFINITY,
            margin: f32::NAN,
            theme: ReaderTheme::Dark,
        });
        assert_eq!(
            (nan.font_size, nan.line_height, nan.margin),
            (16.0, 1.6, 0.1),
            "非有限回落缺省"
        );
    }

    #[test]
    fn effective_font_size_clamps_product() {
        let d = Typography::default();
        // 05 §143：clamp(字号 × font_scale, 12, 32)。
        assert_eq!(effective_font_size(&d, 1.0), 16.0);
        assert_eq!(effective_font_size(&d, 1.5), 24.0);
        assert_eq!(
            effective_font_size(
                &Typography {
                    font_size: 40.0,
                    ..d
                },
                2.0
            ),
            32.0,
            "40×2 钳上界"
        );
        assert_eq!(
            effective_font_size(
                &Typography {
                    font_size: 4.0,
                    ..d
                },
                0.9
            ),
            12.0,
            "极小×压低守住下界 12"
        );
        // 非正/非有限 scale 按 1.0。
        assert_eq!(effective_font_size(&d, 0.0), 16.0);
        assert_eq!(effective_font_size(&d, -2.0), 16.0);
        assert_eq!(effective_font_size(&d, f32::NAN), 16.0);
    }

    #[test]
    fn is_large_text_threshold_at_18px() {
        assert!(!is_large_text(17.9), "低于阈值不算大字");
        assert!(is_large_text(18.0), "18px 即阈值");
        assert!(is_large_text(24.0));
        assert!(!is_large_text(12.0));
    }

    // ====== 翻页/进度族（域 turn_page/page_percent/can_turn 镜像） ======

    #[test]
    fn can_turn_boundary_silence() {
        assert!(!can_turn(&pos(1, Some(10)), PageTurn::Prev), "首页不前翻");
        assert!(can_turn(&pos(2, Some(10)), PageTurn::Prev));
        assert!(can_turn(&pos(1, Some(10)), PageTurn::Next));
        assert!(!can_turn(&pos(10, Some(10)), PageTurn::Next), "末页不后翻");
        assert!(!can_turn(&pos(3, None), PageTurn::Next), "总页未知保守不翻");
        assert!(
            !can_turn(&pos(1, Some(0)), PageTurn::Next),
            "total=0 空书保守不翻"
        );
    }

    #[test]
    fn turn_page_mirrors_domain_saturating() {
        assert_eq!(turn_page(&pos(1, Some(10)), PageTurn::Prev).page, 1);
        assert_eq!(turn_page(&pos(1, Some(10)), PageTurn::Next).page, 2);
        assert_eq!(turn_page(&pos(10, Some(10)), PageTurn::Next).page, 10);
        assert_eq!(turn_page(&pos(10, Some(10)), PageTurn::Prev).page, 9);
        assert_eq!(
            turn_page(&pos(3, None), PageTurn::Next).page,
            4,
            "总页未知不钳上界"
        );
        // 极端页号饱和（本地态损坏的防御口径）。
        assert_eq!(turn_page(&pos(i64::MIN, None), PageTurn::Prev).page, 1);
        assert_eq!(
            turn_page(&pos(i64::MIN, None), PageTurn::Next).page,
            i64::MIN + 1
        );
        assert_eq!(
            turn_page(&pos(i64::MAX, None), PageTurn::Next).page,
            i64::MAX
        );
        assert_eq!(
            turn_page(&pos(i64::MAX, None), PageTurn::Prev).page,
            i64::MAX - 1
        );
        // 恒推进语义不随 total 0 变化。
        assert_eq!(turn_page(&pos(1, Some(0)), PageTurn::Next).page, 2);
    }

    #[test]
    fn page_percent_derives_without_overflow() {
        assert_eq!(page_percent(&pos(3, Some(10))), 30);
        assert_eq!(page_percent(&pos(10, Some(10))), 100, "末页=100%");
        assert_eq!(page_percent(&pos(3, None)), 0, "total 缺失兜底 0");
        assert_eq!(page_percent(&pos(0, Some(10))), 0, "page 0 兜底 0");
        assert_eq!(
            page_percent(&pos(5, Some(0))),
            0,
            "total 0 兜底 0（禁除零）"
        );
        // 大页数不溢出（i128 中间计算；i64 直乘会在 debug 下 panic）。
        assert_eq!(page_percent(&pos(i64::MAX / 2, Some(i64::MAX / 2))), 100);
        assert_eq!(page_percent(&pos(i64::MAX, Some(i64::MAX))), 100);
        assert_eq!(
            page_percent(&pos(100, Some(10))),
            100,
            "page 超 total 先钳制"
        );
        assert_eq!(
            page_percent(&pos(5, Some(-3))),
            0,
            "total 非正（含负）兜底 0"
        );
    }

    // ====== 边缘/夜间/章页族 ======

    #[test]
    fn edge_action_three_zones_and_nan_safe() {
        assert_eq!(edge_action(0.0), EdgeAction::Prev);
        assert_eq!(edge_action(0.24), EdgeAction::Prev, "左 1/4=翻上页");
        assert_eq!(edge_action(0.26), EdgeAction::Center, "中段=工具栏");
        assert_eq!(edge_action(0.74), EdgeAction::Center);
        assert_eq!(edge_action(0.75), EdgeAction::Next, "右 1/4=翻下页");
        assert_eq!(edge_action(1.0), EdgeAction::Next);
        // NaN 比较假 → Center（禁翻页误触）；非有限（inf）同走 Center 保守态。
        assert_eq!(edge_action(f32::NAN), EdgeAction::Center);
        assert_eq!(
            edge_action(f32::INFINITY),
            EdgeAction::Center,
            "右外延非有限保守中段"
        );
        assert_eq!(
            edge_action(f32::NEG_INFINITY),
            EdgeAction::Center,
            "左外延非有限保守中段"
        );
    }

    #[test]
    fn night_toggle_dark_and_day_states() {
        assert_eq!(night_toggle(ReaderTheme::Light), ReaderTheme::Dark);
        assert_eq!(night_toggle(ReaderTheme::Sepia), ReaderTheme::Dark);
        assert_eq!(night_toggle(ReaderTheme::Dark), ReaderTheme::Sepia);
        // 幂等可逆：两次切换回原态（Dark 走 Sepia 桥）。
        let start = ReaderTheme::Light;
        assert_eq!(night_toggle(night_toggle(start)), ReaderTheme::Sepia);
        assert_eq!(
            night_toggle(night_toggle(ReaderTheme::Sepia)),
            ReaderTheme::Sepia
        );
        assert_eq!(
            night_toggle(night_toggle(ReaderTheme::Dark)),
            ReaderTheme::Dark
        );
    }

    #[test]
    fn chapter_first_page_lookup_bounds() {
        assert_eq!(chapter_first_page(&[0, 5, 9], 0), Some(1), "章首页 1 基");
        assert_eq!(chapter_first_page(&[0, 5, 9], 1), Some(6));
        assert_eq!(chapter_first_page(&[0, 5, 9], 2), Some(10));
        assert_eq!(chapter_first_page(&[0, 5, 9], 3), None, "越界 None");
        assert_eq!(chapter_first_page(&[], 0), None);
    }

    #[test]
    fn page_position_self_signed_roundtrip() {
        assert_eq!(page_position_token(42), "p42", "自签格式 BOO-G03");
        assert_eq!(parse_page_position("p42"), Some(42));
        assert_eq!(parse_page_position("42"), Some(42), "兼容裸数字");
        assert_eq!(parse_page_position(" p7 "), Some(7), "先 trim");
        assert_eq!(parse_page_position("p0"), None, "拒 0");
        assert_eq!(parse_page_position("0"), None);
        assert_eq!(parse_page_position("-1"), None, "拒负");
        assert_eq!(parse_page_position("p"), None);
        assert_eq!(parse_page_position(""), None);
        assert_eq!(parse_page_position("pabc"), None, "拒非数字");
        // 服务端语义不透明串原样透传（解析失败路径由 bookmark_line 承接）。
        assert_eq!(parse_page_position("epubcfi(/2/4/10)"), None);
        assert_eq!(parse_page_position(&page_position_token(9)), Some(9));
    }

    // ====== 文案族 ======

    #[test]
    fn format_progress_line_three_states() {
        assert_eq!(
            format_progress_line(3, Some(10), 30),
            "第 3 / 10 页 · 30%",
            "total 已知"
        );
        assert_eq!(
            format_progress_line(3, None, 0),
            "第 3 页 · 进度未知",
            "total 缺失"
        );
        assert_eq!(
            format_progress_line(3, Some(0), 0),
            "第 3 页 · 进度未知",
            "total=0 同缺失"
        );
    }

    #[test]
    fn format_tts_line_four_states_and_empty() {
        assert_eq!(
            format_tts_line(ReaderTtsState::Idle, 0, 0),
            "本页无可朗读文本",
            "空段表优先判"
        );
        assert_eq!(format_tts_line(ReaderTtsState::Idle, 0, 5), "跟读未开始");
        assert_eq!(
            format_tts_line(ReaderTtsState::Speaking, 2, 5),
            "朗读中 · 第 3 / 5 段",
            "段号 1 基化"
        );
        assert_eq!(
            format_tts_line(ReaderTtsState::Paused, 0, 5),
            "已暂停 · 第 1 / 5 段"
        );
        assert_eq!(
            format_tts_line(ReaderTtsState::Finished, 4, 5),
            "本页朗读完成"
        );
    }

    #[test]
    fn bookmark_line_humanizes_kinds_and_positions() {
        // 自签位置 → 「第 N 页」。
        assert_eq!(
            bookmark_line(&sample_bookmark(BOOKMARK_KIND_BOOKMARK, Some("p7"), None)),
            "书签 · 第 7 页"
        );
        // kind 闭集外 → 书签兜底（UI 只读不写语义）。
        assert_eq!(
            bookmark_line(&sample_bookmark(BOOKMARK_KIND_NOTE, None, None)),
            "笔记 · 位置 未知"
        );
        // 服务端不透明串原样透传。
        assert_eq!(
            bookmark_line(&sample_bookmark(
                BOOKMARK_KIND_BOOKMARK,
                Some("epubcfi(/2/4/10)"),
                None
            )),
            "书签 · 位置 epubcfi(/2/4/10)"
        );
        // note 非空追加；空白 note 忽略。
        assert_eq!(
            bookmark_line(&sample_bookmark(
                BOOKMARK_KIND_NOTE,
                Some("p3"),
                Some("写得好")
            )),
            "笔记 · 第 3 页 · 写得好"
        );
        assert_eq!(
            bookmark_line(&sample_bookmark(
                BOOKMARK_KIND_NOTE,
                Some("p3"),
                Some("   ")
            )),
            "笔记 · 第 3 页"
        );
    }

    #[test]
    fn reader_request_label_covers_all_variants() {
        let viewport = Viewport {
            width_px: 800.0,
            height_px: 600.0,
        };
        assert_eq!(
            reader_request_label(&ReaderRequest::OpenBook {
                book_id: "b1".into()
            }),
            "打开书籍"
        );
        assert_eq!(
            reader_request_label(&ReaderRequest::Repaginate {
                book_id: "b1".into(),
                typography: Typography::default(),
                font_scale: 1.0,
                viewport,
            }),
            "重排版面"
        );
        assert_eq!(
            reader_request_label(&ReaderRequest::SaveProgress {
                book_id: "b1".into(),
                position: "p3".into(),
                percent: 30,
            }),
            "保存进度"
        );
        assert_eq!(
            reader_request_label(&ReaderRequest::AddBookmark {
                book_id: "b1".into(),
                position: "p3".into(),
            }),
            "添加书签"
        );
        assert_eq!(
            reader_request_label(&ReaderRequest::RemoveBookmark { id: "m1".into() }),
            "删除书签"
        );
        assert_eq!(
            reader_request_label(&ReaderRequest::TtsStart {
                page_text: "你好。".into(),
                config: TtsConfig::default(),
            }),
            "开始朗读"
        );
        assert_eq!(reader_request_label(&ReaderRequest::TtsPause), "暂停朗读");
        assert_eq!(reader_request_label(&ReaderRequest::TtsResume), "继续朗读");
        assert_eq!(reader_request_label(&ReaderRequest::TtsStop), "停止朗读");
        assert_eq!(reader_request_label(&ReaderRequest::TtsNext), "下一段");
        assert_eq!(reader_request_label(&ReaderRequest::TtsPrev), "上一段");
        // 反馈句式（与 media 页同一句式）。
        assert_eq!(
            reader_feedback("打开书籍", "网络不可达"),
            "打开书籍失败：网络不可达"
        );
    }

    // ====== 镜像函数族（D-RT-01：判据与 hermitix-book 同源双跑） ======

    #[test]
    fn split_segments_mirrors_domain_boundaries() {
        // 句末标点（发声/高亮以整句为单位）。
        assert_eq!(split_segments("你好。世界！"), vec!["你好。", "世界！"]);
        assert_eq!(
            split_segments("Hello world. Next one."),
            vec!["Hello world.", "Next one."]
        );
        assert_eq!(split_segments("走？\n停……；来"), vec!["走？", "停……", "来"]);
        // ASCII '.' 后非空白不切（小数 guard）。
        assert_eq!(split_segments("pi is 3.14 ok"), vec!["pi is 3.14 ok"]);
        // 空白-only 与空文本 → 空表。
        assert!(split_segments("").is_empty());
        assert!(split_segments("   \n\t ").is_empty());
        // 段内 trim（标点后空格不产空段）。
        assert_eq!(split_segments("你好。 世界。"), vec!["你好。", "世界。"]);
    }

    #[test]
    fn split_segments_hard_splits_overlong_like_domain() {
        let long: String = "字".repeat(MAX_SEGMENT_CHARS * 2 + 7);
        let segs = split_segments(&long);
        assert_eq!(segs.len(), 3, "超长段硬切");
        assert_eq!(segs[0].chars().count(), MAX_SEGMENT_CHARS);
        assert_eq!(segs[1].chars().count(), MAX_SEGMENT_CHARS);
        assert_eq!(segs[2].chars().count(), 7);
        // 切点落在内部空白上：块 trim 后入表。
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

    #[test]
    fn normalize_config_clamps_and_falls_back() {
        let c = normalize_config(TtsConfig {
            rate: 9.0,
            volume: -1.0,
        });
        assert_eq!((c.rate, c.volume), (2.0, 0.0), "越界夹区间");
        let nan = normalize_config(TtsConfig {
            rate: f32::NAN,
            volume: f32::INFINITY,
        });
        assert_eq!(nan, TtsConfig::default(), "非有限回落默认");
        assert_eq!(TtsConfig::default().rate, 1.0);
        assert_eq!(TtsConfig::default().volume, 0.8);
    }

    #[test]
    fn loaded_book_payload_clones_and_compares() {
        let book = LoadedBook {
            book_id: "b1".into(),
            title: "夜航西飞".into(),
            author: Some("柏瑞尔·马卡姆".into()),
            toc: vec![TocRow {
                label: "第一章".into(),
                chapter: 0,
            }],
            chapter_starts: vec![0, 5],
            pages: vec![PageView {
                chapter: 0,
                text: "夜航开始了。".into(),
            }],
            position: pos(3, Some(120)),
            typography: Typography::default(),
            bookmarks: vec![sample_bookmark(BOOKMARK_KIND_BOOKMARK, Some("p3"), None)],
        };
        let cloned = book.clone();
        assert_eq!(book, cloned, "事件载荷可克隆等值");
        assert_eq!(cloned.pages.len(), 1);
        assert_eq!(cloned.toc[0].chapter, 0);
        assert_eq!(cloned.chapter_starts, vec![0, 5]);
    }

    #[test]
    fn design_tokens_pinned() {
        // 设计令牌钉死（05 §368 / FM-BOO-12 / 边缘区口径）。
        assert_eq!(TOOLBAR_AUTO_HIDE_MS, 3_000);
        assert_eq!(REPAGINATE_DEBOUNCE_MS, 300);
        assert_eq!(EDGE_ZONE_RATIO, 0.25);
        assert_eq!(MAX_SEGMENT_CHARS, 120);
        assert_eq!(BOOKMARK_KIND_BOOKMARK, "bookmark");
        assert_eq!(BOOKMARK_KIND_NOTE, "note");
        // ReaderTtsState 默认=Idle（未起播）。
        assert_eq!(ReaderTtsState::default(), ReaderTtsState::Idle);
    }
}

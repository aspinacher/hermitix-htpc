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

#[allow(unused_imports)]
use std::cell::{Cell, RefCell};
#[allow(unused_imports)]
use std::rc::Rc;
#[allow(unused_imports)]
use std::sync::{Arc, Mutex};

#[allow(unused_imports)]
use async_channel::Sender;
#[allow(unused_imports)]
use gtk4::gdk;
#[allow(unused_imports)]
use gtk4::glib;
#[allow(unused_imports)]
use gtk4::prelude::*;
#[allow(unused_imports)]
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
pub(crate) fn remove_pending_source(slot: &RefCell<Option<glib::SourceId>>) {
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
pub(crate) enum ReaderPanel {
    Toc,
    Bookmarks,
    Aa,
    Tts,
}

/// 跟读面板视图态（UI 侧镜像：驱动段表高亮与面板文案；app 回传权威态）。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct TtsView {
    pub(crate) state: ReaderTtsState,
    pub(crate) segment_index: usize,
    pub(crate) segment_count: usize,
}

impl TtsView {
    pub(crate) fn reset(&mut self) {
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
    pub(crate) content: GtkBox,
    pub(crate) chapter_label: Label,
    pub(crate) text_label: Label,
    pub(crate) scroll_text: ScrolledWindow,
    pub(crate) segment_list: ListBox,
    pub(crate) scroll_segments: ScrolledWindow,
    pub(crate) hint: Label,
    pub(crate) progress_bar: ProgressBar,
    pub(crate) progress_label: Label,
    // —— 工具栏（3s 自动隐藏）——
    pub(crate) toolbar: GtkBox,
    pub(crate) prev_button: Button,
    pub(crate) next_button: Button,
    pub(crate) toc_button: Button,
    pub(crate) bookmark_button: Button,
    pub(crate) aa_button: Button,
    pub(crate) tts_button: Button,
    pub(crate) night_button: Button,
    pub(crate) exit_button: Button,
    // —— 目录抽屉 ——
    pub(crate) toc_drawer: GtkBox,
    pub(crate) toc_list: ListBox,
    pub(crate) toc_count_label: Label,
    // —— 书签抽屉 ——
    pub(crate) bookmarks_drawer: GtkBox,
    pub(crate) bookmark_list: ListBox,
    pub(crate) bookmark_count_label: Label,
    // —— Aa 排版面板（四旋钮）——
    pub(crate) aa_panel: GtkBox,
    pub(crate) font_spin: SpinButton,
    pub(crate) line_spin: SpinButton,
    pub(crate) margin_spin: SpinButton,
    pub(crate) theme_chips: [Button; 3],
    // —— TTS 跟读面板（两旋钮 + 段控件 + 当前段预览）——
    pub(crate) tts_panel: GtkBox,
    pub(crate) tts_state_label: Label,
    pub(crate) tts_preview_label: Label,
    pub(crate) tts_toggle_button: Button,
    pub(crate) tts_prev_button: Button,
    pub(crate) tts_next_button: Button,
    pub(crate) tts_stop_button: Button,
    pub(crate) rate_spin: SpinButton,
    pub(crate) volume_spin: SpinButton,
    // —— 视图态 ——
    pub(crate) pages: Rc<RefCell<Vec<PageView>>>,
    pub(crate) chapter_starts: Rc<RefCell<Vec<usize>>>,
    pub(crate) toc: Rc<RefCell<Vec<TocRow>>>,
    pub(crate) position: Rc<RefCell<ReadingPosition>>,
    pub(crate) typography: Rc<RefCell<Typography>>,
    pub(crate) font_scale: Rc<Cell<f32>>,
    pub(crate) bookmarks: Rc<RefCell<Vec<BookmarkRow>>>,
    pub(crate) segments: Rc<RefCell<Vec<String>>>,
    pub(crate) tts_view: Rc<RefCell<TtsView>>,
    pub(crate) tts_config: Rc<RefCell<TtsConfig>>,
    /// 旋钮回写抑制位（set_value 回环防护）。
    pub(crate) suppress_knob: Rc<Cell<bool>>,
    pub(crate) hide_source: Rc<RefCell<Option<glib::SourceId>>>,
    pub(crate) repaginate_source: Rc<RefCell<Option<glib::SourceId>>>,
    /// 阅读文本字号 CSS（单提供者实例：load_from_string 换值不累积）。
    pub(crate) text_css: Rc<gtk4::CssProvider>,
    /// 回合通道发送端（app 执行器每次请求克隆一份）。
    pub(crate) events_sender: Sender<ReaderEvent>,
    pub(crate) context: ReaderPageContext,
}

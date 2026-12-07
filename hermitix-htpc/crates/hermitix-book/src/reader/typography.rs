// book reader typography (rule-22 split)
#[allow(unused_imports)]
use serde::{Deserialize, Serialize};

/// 正文字号区间（px）——05 §368：12~32 clamp。
pub const FONT_SIZE_MIN_PX: f32 = 12.0;
pub const FONT_SIZE_MAX_PX: f32 = 32.0;
/// 行距区间——05 §368：1.2~2.0。
pub const LINE_HEIGHT_MIN: f32 = 1.2;
pub const LINE_HEIGHT_MAX: f32 = 2.0;
/// 页边距区间（占屏宽比）——05 §368：0~0.25。
pub const MARGIN_RATIO_MIN: f32 = 0.0;
pub const MARGIN_RATIO_MAX: f32 = 0.25;
/// 大字判定阈值（px）——适龄验收：生效字号 ≥18px 判为大字。
pub const LARGE_TEXT_THRESHOLD_PX: f32 = 18.0;

/// 阅读主题三选（05 §368：light/dark/sepia；N 夜间护眼 = dark；sepia = 护眼底色）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ReaderTheme {
    #[default]
    Light,
    Dark,
    Sepia,
}

impl ReaderTheme {
    pub const ALL: [Self; 3] = [Self::Light, Self::Dark, Self::Sepia];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Light => "浅色",
            Self::Dark => "深色",
            Self::Sepia => "护眼",
        }
    }

    /// 序列化键名（与 config.example.toml `[book].theme` 小写枚举同源）。
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Light => "light",
            Self::Dark => "dark",
            Self::Sepia => "sepia",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "light" => Some(Self::Light),
            "dark" => Some(Self::Dark),
            "sepia" => Some(Self::Sepia),
            _ => None,
        }
    }
}

/// 排版四旋钮（FM-BOO-12：字号/行距/边距/主题；切换 ≤1s 生效且重排不丢阅读
/// 位置——位置保持归调用方。F16「仅本书另设四旋钮」M5 不做：本结构即全局唯一
/// 阅读四旋钮；缺省值与 config.example.toml `[book]` 段同源 16/1.6/0.1/sepia）。
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Typography {
    /// 正文字号（px）。
    pub font_size: f32,
    /// 行距倍率。
    pub line_height: f32,
    /// 页边距（占屏宽比）。
    pub margin: f32,
    /// 阅读主题（light/dark/sepia）。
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

/// 排版钳制（NaN/非有限回落缺省；越界夹区间——05 §368 四区间边界字面值）。
/// 纯函数可单测。
pub fn normalize_typography(mut t: Typography) -> Typography {
    let d = Typography::default();
    if !t.font_size.is_finite() {
        t.font_size = d.font_size;
    }
    t.font_size = t.font_size.clamp(FONT_SIZE_MIN_PX, FONT_SIZE_MAX_PX);
    if !t.line_height.is_finite() {
        t.line_height = d.line_height;
    }
    t.line_height = t.line_height.clamp(LINE_HEIGHT_MIN, LINE_HEIGHT_MAX);
    if !t.margin.is_finite() {
        t.margin = d.margin;
    }
    t.margin = t.margin.clamp(MARGIN_RATIO_MIN, MARGIN_RATIO_MAX);
    t
}

/// 生效字号（05 §2.3 阅读器继承行：`clamp(book.font_size × font_scale, 12, 32)`；
/// **行距/边距不乘** font_scale。全局 font_scale 取 `[theme].font_scale`
/// （hermitix-core ConfigStore 四档 0.9/1.0/1.25/1.5；本 crate 零 core 依赖，
/// 由调用方把 `FontScale::value()` 数值传入）。font_scale 非正/非有限按 1.0 计。
pub fn effective_font_size(t: &Typography, font_scale: f32) -> f32 {
    let scale = if font_scale.is_finite() && font_scale > 0.0 {
        font_scale
    } else {
        1.0
    };
    (t.font_size * scale).clamp(FONT_SIZE_MIN_PX, FONT_SIZE_MAX_PX)
}

/// FM-BOO-12 大字判定：生效字号（已叠全局 font_scale）≥18px 判为大字。
pub fn is_large_text(t: &Typography, font_scale: f32) -> bool {
    effective_font_size(t, font_scale) >= LARGE_TEXT_THRESHOLD_PX
}

// ====== 翻页导航（BOO-13：三种触发=app 层输入面，本模块只做派生） ======

/// 翻页方向（点屏幕边缘 / 方向键 / 音量键三种触发在 app 层归一后传入）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageTurn {
    Prev,
    Next,
}

/// 阅读位置（页码 + 总页数；position 不透明串由进度快照另行承载，BOO-G03）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadingPosition {
    pub book_id: String,
    /// 当前页（1 起）。
    pub page: i64,
    /// 总页数（None=未探测/流式文档，不钳上界）。
    pub total_pages: Option<i64>,
}

/// 翻页派生（clamp：首页不前翻、末页不后翻；total 未知=不钳上界）。
/// 页码算术饱和（i64::MIN/MAX 极端态不溢出：本地态损坏时回绕页号会顺带污染
/// percent 派生，与 page_percent 的 i128 硬化同族）。
pub fn turn_page(pos: &ReadingPosition, turn: PageTurn) -> ReadingPosition {
    let mut next = pos.clone();
    next.page = match turn {
        PageTurn::Prev => pos.page.saturating_sub(1).max(1),
        PageTurn::Next => match pos.total_pages {
            Some(total) if total >= 1 => pos.page.saturating_add(1).min(total),
            _ => pos.page.saturating_add(1),
        },
    };
    next
}

/// 页码 → percent 派生（total 缺失或无效应 0；percent=page/total 整百下取，
/// clamp 0..=100；供进度上报与进度条展示）。i128 中间计算防大页数乘法溢出。
pub fn page_percent(pos: &ReadingPosition) -> i64 {
    match pos.total_pages {
        Some(total) if total > 0 && pos.page > 0 => {
            let page = pos.page.min(total) as i128;
            ((page * 100 / total as i128) as i64).clamp(0, 100)
        }
        _ => 0,
    }
}

// core config prefs types (rule-22 split)

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum Theme {
    #[default]
    Dark,
    Light,
    Ocean,
}

impl Theme {
    pub const ALL: [Self; 3] = [Self::Dark, Self::Light, Self::Ocean];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Dark => "深色",
            Self::Light => "浅色",
            Self::Ocean => "海洋",
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Dark => "Dark",
            Self::Light => "Light",
            Self::Ocean => "Ocean",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "dark" => Some(Self::Dark),
            "light" => Some(Self::Light),
            "ocean" => Some(Self::Ocean),
            _ => None,
        }
    }

    pub const fn from_index(index: u32) -> Self {
        match index {
            1 => Self::Light,
            2 => Self::Ocean,
            _ => Self::Dark,
        }
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum FontScale {
    Small,
    #[default]
    Normal,
    Large,
    ExtraLarge,
}

impl FontScale {
    pub const ALL: [Self; 4] = [Self::Small, Self::Normal, Self::Large, Self::ExtraLarge];

    pub const fn value(self) -> f32 {
        match self {
            Self::Small => 0.9,
            Self::Normal => 1.0,
            Self::Large => 1.25,
            Self::ExtraLarge => 1.5,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Small => "0.9",
            Self::Normal => "1.0",
            Self::Large => "1.25",
            Self::ExtraLarge => "1.5",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Small => "90%",
            Self::Normal => "100%",
            Self::Large => "125%",
            Self::ExtraLarge => "150%",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().trim_matches(['"', '\'']) {
            "0.9" => Some(Self::Small),
            "1" | "1.0" => Some(Self::Normal),
            "1.25" => Some(Self::Large),
            "1.5" => Some(Self::ExtraLarge),
            _ => None,
        }
    }

    pub const fn from_index(index: u32) -> Self {
        match index {
            0 => Self::Small,
            2 => Self::Large,
            3 => Self::ExtraLarge,
            _ => Self::Normal,
        }
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Appearance {
    pub theme: Theme,
    pub font_scale: FontScale,
}

impl Appearance {
    pub const fn from_selection(theme_index: u32, font_scale_index: u32) -> Self {
        Self {
            theme: Theme::from_index(theme_index),
            font_scale: FontScale::from_index(font_scale_index),
        }
    }
}

/// 窗口尺寸（`[window]` 段持久化形态；㊿+16轮 · 调研库清单⑭「窗口 bounds 持久化」）。
///
/// 口径（本轮只持久化**尺寸**，**不持久化位置**）：
/// - **位置**持久化需 gdk4 显示器范围校验（多屏/拔屏后位置可能越界）→ 需额外依赖与屏幕 API，**留下一轮**；
/// - **尺寸**持久化零新增依赖，且恢复时用 `normalized` 夹到合法区间（禁越界尺寸撑破布局）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WindowSize {
    pub width: i32,
    pub height: i32,
}

impl WindowSize {
    /// 窗口最小尺寸（与 UI 层 `set_size_request(900, 600)` 同口径；**禁**小于此值）。
    pub const MIN_WIDTH: i32 = 900;
    pub const MIN_HEIGHT: i32 = 600;
    /// 窗口最大尺寸（超过 4K 的值视为非法配置 → 回落 None）。
    pub const MAX_WIDTH: i32 = 3840;
    pub const MAX_HEIGHT: i32 = 2160;

    /// 归一化（纯函数）：非法或越界 → `None`（**禁**把越界尺寸写进配置/应用）。
    pub fn normalized(width: i32, height: i32) -> Option<Self> {
        if width < Self::MIN_WIDTH || height < Self::MIN_HEIGHT {
            return None;
        }
        if width > Self::MAX_WIDTH || height > Self::MAX_HEIGHT {
            return None;
        }
        Some(Self { width, height })
    }
}

/// 阅读排版四旋钮（`[book]` 段持久化形态；键名与 `config.example.toml` 同源：
/// `font_size`/`line_height`/`margin_ratio`/`theme`）。
///
/// 边界（RT-4）：core 零 hermitix-book 依赖——字段为原语，`theme` 为字符串
/// （域 `ReaderTheme::parse` 三值 light/dark/sepia），值域钳制的单一事实源在
/// 域层 `normalize_typography`；本结构只承接「显式配置过的值」。整节缺键/非法
/// 值 → `None` + warning（小步解释器口径，同 `[theme]` 未知值回退），app 侧用
/// 域缺省兜底（不是本层兜底）。
#[derive(Debug, Clone, PartialEq)]
pub struct ReaderPrefs {
    /// 字号 px（域钳制 12..=32）。
    pub font_size: f32,
    /// 行距倍率（域钳制 1.2..=2.0）。
    pub line_height: f32,
    /// 页边距占屏宽比（域钳制 0.0..=0.25）。
    pub margin_ratio: f32,
    /// 阅读主题键（light/dark/sepia；域 `ReaderTheme::parse`）。
    pub theme: String,
}

/// 朗读两旋钮（`[tts]` 段持久化形态；键名 `rate`/`volume`，随 RT-4 批次入
/// `config.example.toml`）。值域钳制同域 `normalize_config`（0.5..=2.0 / 0.0..=1.0）。
#[derive(Debug, Clone, PartialEq)]
pub struct TtsPrefs {
    /// 语速倍率。
    pub rate: f32,
    /// 音量。
    pub volume: f32,
}

/// 泄漏哨兵四旋钮（`[leak_sentinel]` 段持久化形态，P1-6；键名与
/// `config.example.toml` 同源：`sample_interval_secs`/`window_secs`/
/// `slope_limit_mib_per_hour`/`cooldown_secs`，均为整数）。
///
/// None=**哨兵未启用**（段头缺席即静默 None；有段头而键不齐 → warning + 段丢弃，
/// 不启动——反「代码兜底默认」：core 不自备 07 建议值，缺省开关由本段显式打开）。
/// 值到 `crate::leak::LeakSentinelConfig` 的换算与 validate 在 app 桥。
#[derive(Debug, Clone, PartialEq)]
pub struct LeakSentinelPrefs {
    /// 采样间隔（秒）。
    pub sample_interval_secs: u64,
    /// 滑动窗口（秒）。
    pub window_secs: u64,
    /// 斜率上限（MiB/h）。
    pub slope_limit_mib_per_hour: u64,
    /// 判定冷却（秒）。
    pub cooldown_secs: u64,
}

/// 家长控制初始策略集（`[parental]` 段持久化形态，Q9 终签 00 §B.1：总开关
/// 默认关闭、初始 60min/日、周末 10:00-21:00；2026-11-27 签署，终裁若翻改
/// 只动本默认值与设置页默认值）。
///
/// 四键 = 总开关 + 日限额 + 周末时段起止。时段以「当日分钟数」表示
/// （0..=1439，600=10:00、1260=21:00）——UI 旋钮与比较运算同口径，禁
/// "HH:MM" 字符串二义解析。None=**段缺席**（未显式配置，app 侧回落
/// `q9_policy()`）；段头在场即显式配置，缺键取终签默认值并记 warning
/// （透明披露取过哪些默认，区别于 leak_sentinel 的「键不齐即丢弃」——
/// 家长控制有签署的初始策略基线，哨兵没有）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ParentalPrefs {
    /// 总开关（默认 false=关闭——Q9 终签「总开关默认关闭」）。
    pub enabled: bool,
    /// 每日使用限额（分钟；终签初始值 60）。语义解释（0=不限制/禁用等）
    /// 归 COM-12 强制执行批，本层只承接显式配置过的值。
    pub daily_limit_minutes: u32,
    /// 周末时段起（当日分钟数 0..=1439；终签初始值 600=10:00）。
    pub weekend_start_minutes: u16,
    /// 周末时段止（当日分钟数 0..=1439；终签初始值 1260=21:00）。
    pub weekend_end_minutes: u16,
}

impl ParentalPrefs {
    /// Q9 终签签署的初始策略集（00 §B.1 2026-11-27）：总开关默认关 +
    /// 60min/日 + 周末 10:00-21:00。段缺席时 app 侧的本值回落单一事实源。
    pub const fn q9_policy() -> Self {
        Self {
            enabled: false,
            daily_limit_minutes: 60,
            weekend_start_minutes: 600,
            weekend_end_minutes: 1260,
        }
    }
}

//! 本地配置 DTO 与小步 ConfigStore（02 §4.3/§5.3，05 §9.3）。
//!
//! 本批只解释并更新 `[theme].mode/font_scale`，不是通用 TOML 解析器。其余键、注释与
//! Section 在保存时保留；非法外观值按 Profile 默认值回退并记录警告。写入采用同目录
//! 临时文件 + 备份恢复，避免崩溃时把唯一配置截成空文件。watch 热重载与防抖另批接入。

use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::profile::Profile;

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

#[derive(Debug, Clone, PartialEq)]
pub struct Config {
    pub appearance: Appearance,
    /// 服务端地址（`[network] server_url`，本地偏好 carve-out；None=未配置——
    /// 反硬编码纪律：不落任何默认地址，缺省由设置页/发现流程显式提供）。
    pub server_url: Option<String>,
    /// 阅读排版四旋钮（`[book]` 段；None=未配置——app 侧回落 hermitix-book 域
    /// `Typography` 缺省，缺省值单一事实源在域层，本层不复制第二份）。
    pub reader: Option<ReaderPrefs>,
    /// 朗读两旋钮（`[tts]` 段；None=未配置——app 侧回落 hermitix-book `tts::TtsConfig`
    /// 域缺省，同上）。
    pub tts: Option<TtsPrefs>,
    /// 泄漏哨兵四旋钮（`[leak_sentinel]` 段，P1-6；None=哨兵未启用——
    /// 显式配置才启动；key 语义见 `LeakSentinelPrefs`）。
    pub leak_sentinel: Option<LeakSentinelPrefs>,
    /// 家长控制初始策略（`[parental]` 段，Q9；None=段缺席未显式配置——
    /// app 侧回落 `ParentalPrefs::q9_policy()` 终签默认策略）。
    pub parental: Option<ParentalPrefs>,
    /// 壳层最近活动域（`[shell] last_active_domain`，Q1 余项；None=未记录——
    /// 启动回落总览）。词汇单一事实源在 `hermitix_ui::pages::PAGES`（core 零
    /// ui 依赖纪律，不复制第二份词汇表）；本层只承接显式记录过的页面 id 原样
    /// 字符串，合法性（是否在场页面）由壳层恢复时判定，禁在此层预校验词汇。
    pub last_active_domain: Option<String>,
}

impl Config {
    fn for_profile(profile: &Profile) -> Self {
        Self {
            appearance: Appearance {
                theme: Theme::Dark,
                font_scale: if profile.name() == "grandpa" {
                    FontScale::Large
                } else {
                    FontScale::Normal
                },
            },
            server_url: None,
            reader: None,
            tts: None,
            leak_sentinel: None,
            parental: None,
            last_active_domain: None,
        }
    }

    /// 家长控制生效策略：段显式配置优先；段缺席回落 `ParentalPrefs::q9_policy()`
    /// （终签默认策略）。消费方（设置页展示 / COM-12 强制执行）统一走本口，
    /// 禁各处自备默认值——反硬编码单一事实源。
    pub fn parental_policy(&self) -> ParentalPrefs {
        self.parental.unwrap_or_else(ParentalPrefs::q9_policy)
    }
}

#[derive(Debug)]
pub struct ConfigStore {
    path: PathBuf,
    source: String,
    config: Config,
    warnings: Vec<String>,
}

impl ConfigStore {
    /// 读取指定 Profile 的配置；文件不存在时只返回默认值，不提前写盘。
    pub fn load(profile: &Profile) -> Result<Self, ConfigError> {
        let path = profile.config_path();
        recover_interrupted_swap(&path)?;
        let default = Config::for_profile(profile);
        let source = match fs::read_to_string(&path) {
            Ok(source) => source,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                default_source(default.clone())
            }
            Err(error) => return Err(ConfigError::io("读取", &path, error)),
        };
        let (config, warnings) = parse_config(&source, default);
        Ok(Self {
            path,
            source,
            config,
            warnings,
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// 保存阅读排版四旋钮（`[book]` 段；键名与 `config.example.toml` 同源）。
    ///
    /// 整节四键一次性重写（同 save_appearance 口径：先整体重写文本再原子落盘，
    /// 成功后推进内存快照）；钳制不做——值域单一事实源在域 `normalize_typography`，
    /// 调用方（app 桥）落盘前已完成域侧钳制。None→Some 的「首次显式配置」由段缺失
    /// 分支处理（文末追加带空行分隔），其余节与注释原文保留。
    pub fn save_reader_prefs(&mut self, prefs: ReaderPrefs) -> Result<(), ConfigError> {
        let updated = update_section(
            &self.source,
            "book",
            &[
                ("font_size", format!("font_size = {}", prefs.font_size)),
                (
                    "line_height",
                    format!("line_height = {}", prefs.line_height),
                ),
                (
                    "margin_ratio",
                    format!("margin_ratio = {}", prefs.margin_ratio),
                ),
                ("theme", format!("theme = \"{}\"", prefs.theme)),
            ],
        );
        write_recoverable(&self.path, updated.as_bytes())?;
        self.source = updated;
        self.config.reader = Some(prefs);
        self.warnings.clear();
        Ok(())
    }

    /// 保存朗读两旋钮（`[tts]` 段；键名 `rate`/`volume`）。口径同
    /// save_reader_prefs：整节重写 + 原子落盘 + 内存推进，钳制归域。
    pub fn save_tts_prefs(&mut self, prefs: TtsPrefs) -> Result<(), ConfigError> {
        let updated = update_section(
            &self.source,
            "tts",
            &[
                ("rate", format!("rate = {}", prefs.rate)),
                ("volume", format!("volume = {}", prefs.volume)),
            ],
        );
        write_recoverable(&self.path, updated.as_bytes())?;
        self.source = updated;
        self.config.tts = Some(prefs);
        self.warnings.clear();
        Ok(())
    }

    /// 保存家长控制策略（`[parental]` 段四键一次性重写；口径同
    /// save_reader_prefs：整节重写 + 原子落盘 + 内存推进）。 weekends 时段
    /// 写分钟数（0..=1439），与 parse 同口径。
    pub fn save_parental_prefs(&mut self, prefs: ParentalPrefs) -> Result<(), ConfigError> {
        let updated = update_section(
            &self.source,
            "parental",
            &[
                ("enabled", format!("enabled = {}", prefs.enabled)),
                (
                    "daily_limit_minutes",
                    format!("daily_limit_minutes = {}", prefs.daily_limit_minutes),
                ),
                (
                    "weekend_start_minutes",
                    format!("weekend_start_minutes = {}", prefs.weekend_start_minutes),
                ),
                (
                    "weekend_end_minutes",
                    format!("weekend_end_minutes = {}", prefs.weekend_end_minutes),
                ),
            ],
        );
        write_recoverable(&self.path, updated.as_bytes())?;
        self.source = updated;
        self.config.parental = Some(prefs);
        self.warnings.clear();
        Ok(())
    }

    /// 保存壳层最近活动域（`[shell] last_active_domain` 单键重写；口径同
    /// save_reader_prefs：整节重写 + 原子落盘 + 内存推进，成功后清 warnings）。
    ///
    /// 调用方（壳层导航收口）已限定只记录域页 id（ui::pages::PAGES 前七项）；
    /// 空串 = 清除记录（回落总览），非空才落盘。词汇合法性不在本层校验。
    pub fn save_last_active_domain(&mut self, domain: &str) -> Result<(), ConfigError> {
        let trimmed = domain.trim();
        let updated = update_section(
            &self.source,
            "shell",
            &[(
                "last_active_domain",
                format!("last_active_domain = \"{}\"", trimmed),
            )],
        );
        write_recoverable(&self.path, updated.as_bytes())?;
        self.source = updated;
        self.config.last_active_domain = (!trimmed.is_empty()).then(|| trimmed.to_string());
        self.warnings.clear();
        Ok(())
    }

    pub fn config(&self) -> Config {
        self.config.clone()
    }

    pub fn warnings(&self) -> &[String] {
        &self.warnings
    }

    /// 保存外观并更新内存快照；只有完整落盘后才推进内存状态。
    pub fn save_appearance(&mut self, appearance: Appearance) -> Result<(), ConfigError> {
        let updated = update_appearance(&self.source, appearance);
        write_recoverable(&self.path, updated.as_bytes())?;
        self.source = updated;
        self.config.appearance = appearance;
        self.warnings.clear();
        Ok(())
    }

    /// 保存服务端地址（`[network] server_url`；None=清除该键）。
    ///
    /// 与 save_appearance 同构：先整体重写文本再原子落盘，成功后推进内存快照；
    /// 其余 Section（theme/language/自定义键）按原文保留，重复自有键收敛为一个。
    pub fn save_server_url(&mut self, server_url: Option<String>) -> Result<(), ConfigError> {
        let updated = update_network(&self.source, server_url.as_deref());
        write_recoverable(&self.path, updated.as_bytes())?;
        self.source = updated;
        self.config.server_url = server_url.filter(|url| !url.trim().is_empty());
        self.warnings.clear();
        Ok(())
    }
}

fn default_source(config: Config) -> String {
    format!(
        "version = 5\nlanguage = \"zh-CN\"\n\n[theme]\nmode = \"{}\"\nfont_scale = {}\n",
        config.appearance.theme.as_str(),
        config.appearance.font_scale.as_str()
    )
}

fn parse_config(source: &str, mut config: Config) -> (Config, Vec<String>) {
    let mut warnings = Vec::new();
    let mut in_theme = false;
    let mut in_network = false;
    let mut in_reader = false;
    let mut in_tts = false;
    let mut in_leak_sentinel = false;
    let mut in_parental = false;
    let mut in_shell = false;
    let mut seen_reader = false;
    let mut seen_tts = false;
    let mut seen_leak_sentinel = false;
    let mut seen_parental = false;
    let mut seen_shell = false;
    // [book]/[tts] 段累积（整节键齐才 Some；缺键/非法 → warning 段丢弃，
    // app 侧回落域缺省——core 不自备缺省值，反硬编码纪律）。
    let mut rd_font: Option<f32> = None;
    let mut rd_line: Option<f32> = None;
    let mut rd_margin: Option<f32> = None;
    let mut rd_theme: Option<String> = None;
    let mut tts_rate: Option<f32> = None;
    let mut tts_volume: Option<f32> = None;
    // [leak_sentinel] 段累积（P1-6：整节键齐才 Some=哨兵启用；段头缺席静默 None）。
    let mut ls_sample: Option<u64> = None;
    let mut ls_window: Option<u64> = None;
    let mut ls_slope: Option<u64> = None;
    let mut ls_cooldown: Option<u64> = None;
    // [shell] 段累积（Q1 余项：单键原样承接，非法/空值 → warning 后按未记录）。
    let mut sh_domain: Option<String> = None;
    // [parental] 段累积（Q9：段头在场即显式配置；缺键取终签默认值并 warning）。
    let mut pa_enabled: Option<bool> = None;
    let mut pa_limit: Option<u32> = None;
    let mut pa_weekend_start: Option<u16> = None;
    let mut pa_weekend_end: Option<u16> = None;
    for raw_line in source.lines() {
        let line = raw_line.trim();
        if is_section_header(line) {
            in_theme = line.eq_ignore_ascii_case("[theme]");
            in_network = line.eq_ignore_ascii_case("[network]");
            in_reader = line.eq_ignore_ascii_case("[book]");
            in_tts = line.eq_ignore_ascii_case("[tts]");
            in_leak_sentinel = line.eq_ignore_ascii_case("[leak_sentinel]");
            in_parental = line.eq_ignore_ascii_case("[parental]");
            in_shell = line.eq_ignore_ascii_case("[shell]");
            seen_reader |= in_reader;
            seen_tts |= in_tts;
            seen_leak_sentinel |= in_leak_sentinel;
            seen_parental |= in_parental;
            seen_shell |= in_shell;
            continue;
        }
        if !in_theme
            && !in_network
            && !in_reader
            && !in_tts
            && !in_leak_sentinel
            && !in_parental
            && !in_shell
        {
            continue;
        }
        let content = line.split('#').next().unwrap_or_default().trim();
        let Some((key, value)) = content.split_once('=') else {
            continue;
        };
        let key = key.trim();
        let value = value.trim();
        if in_network {
            if key.eq_ignore_ascii_case("server_url") {
                let unquoted = value.trim_matches(['"', '\'']).trim();
                config.server_url = (!unquoted.is_empty()).then(|| unquoted.to_string());
            }
            continue;
        }
        if in_reader {
            if key.eq_ignore_ascii_case("font_size") {
                rd_font = parse_f32_field(key, value, &mut warnings).or(rd_font);
            } else if key.eq_ignore_ascii_case("line_height") {
                rd_line = parse_f32_field(key, value, &mut warnings).or(rd_line);
            } else if key.eq_ignore_ascii_case("margin_ratio") {
                rd_margin = parse_f32_field(key, value, &mut warnings).or(rd_margin);
            } else if key.eq_ignore_ascii_case("theme") {
                let unquoted = value.trim_matches(['"', '\'']).trim();
                if unquoted.is_empty() {
                    warnings.push(format!("阅读主题 {value:?} 为空，[book] 段按未配置处理"));
                } else {
                    // 合法性（light/dark/sepia 闭集）在域 ReaderTheme::parse 单点裁决，
                    // core 不复制闭集（反硬编码：单一事实源）。
                    rd_theme = Some(unquoted.to_string());
                }
            }
            continue;
        }
        if in_tts {
            if key.eq_ignore_ascii_case("rate") {
                tts_rate = parse_f32_field(key, value, &mut warnings).or(tts_rate);
            } else if key.eq_ignore_ascii_case("volume") {
                tts_volume = parse_f32_field(key, value, &mut warnings).or(tts_volume);
            }
            continue;
        }
        if in_leak_sentinel {
            if key.eq_ignore_ascii_case("sample_interval_secs") {
                ls_sample = parse_u64_field(key, value, &mut warnings).or(ls_sample);
            } else if key.eq_ignore_ascii_case("window_secs") {
                ls_window = parse_u64_field(key, value, &mut warnings).or(ls_window);
            } else if key.eq_ignore_ascii_case("slope_limit_mib_per_hour") {
                ls_slope = parse_u64_field(key, value, &mut warnings).or(ls_slope);
            } else if key.eq_ignore_ascii_case("cooldown_secs") {
                ls_cooldown = parse_u64_field(key, value, &mut warnings).or(ls_cooldown);
            }
            continue;
        }
        if in_shell {
            if key.eq_ignore_ascii_case("last_active_domain") {
                let unquoted = value.trim_matches(['"', '\'']).trim();
                if unquoted.is_empty() {
                    warnings.push(format!(
                        "壳层域记录 {value:?} 为空，[shell] 段按未记录处理（启动回落总览）"
                    ));
                } else {
                    // 词汇校验壳层单点（ui::pages::PAGES）：core 不复制页面表，
                    // 未知名恢复时由壳层回落总览（见 ui resolve_start_domain）。
                    sh_domain = Some(unquoted.to_string());
                }
            }
            continue;
        }
        if in_parental {
            if key.eq_ignore_ascii_case("enabled") {
                pa_enabled = parse_bool_field(key, value, &mut warnings).or(pa_enabled);
            } else if key.eq_ignore_ascii_case("daily_limit_minutes") {
                pa_limit = parse_u32_field(key, value, &mut warnings).or(pa_limit);
            } else if key.eq_ignore_ascii_case("weekend_start_minutes") {
                pa_weekend_start =
                    parse_minutes_field(key, value, &mut warnings).or(pa_weekend_start);
            } else if key.eq_ignore_ascii_case("weekend_end_minutes") {
                pa_weekend_end = parse_minutes_field(key, value, &mut warnings).or(pa_weekend_end);
            }
            continue;
        }
        if key.eq_ignore_ascii_case("mode") {
            let unquoted = value.trim_matches(['"', '\'']);
            if let Some(theme) = Theme::parse(unquoted) {
                config.appearance.theme = theme;
            } else {
                warnings.push(format!(
                    "未知主题 {unquoted:?}，已回退{}",
                    config.appearance.theme.label()
                ));
            }
        } else if key.eq_ignore_ascii_case("font_scale") {
            if let Some(scale) = FontScale::parse(value) {
                config.appearance.font_scale = scale;
            } else {
                warnings.push(format!(
                    "未知字号倍率 {value:?}，已回退{}",
                    config.appearance.font_scale.label()
                ));
            }
        }
    }
    config.reader = seen_reader
        .then(|| reader_prefs(rd_font, rd_line, rd_margin, rd_theme, &mut warnings))
        .flatten();
    // 段头缺席 = 未配置（None，静默；不是告警）；段头有而键不齐才 warning 丢弃。
    config.tts = seen_tts
        .then(|| tts_prefs(tts_rate, tts_volume, &mut warnings))
        .flatten();
    // [leak_sentinel]：缺席静默 None=哨兵不启动；有段头键不齐 → warning 丢弃
    // （同 [tts] 口径，但回落不是「域缺省哨兵」而是「哨兵不启用」）。
    config.leak_sentinel = seen_leak_sentinel
        .then(|| leak_sentinel_prefs(ls_sample, ls_window, ls_slope, ls_cooldown, &mut warnings))
        .flatten();
    // [parental]：段头缺席静默 None=未显式配置（app 回落 q9_policy）；段头在场
    // 即显式配置——缺键取终签默认值并 warning（透明披露，非静默兜底）。
    config.parental = seen_parental.then(|| {
        parental_prefs(
            pa_enabled,
            pa_limit,
            pa_weekend_start,
            pa_weekend_end,
            &mut warnings,
        )
    });
    // [shell]：段头缺席静默 None（未记录过，启动回落总览）；显式空值已按未记录
    // 处理并 warning（见 in_shell 分支）。
    let _ = seen_shell;
    config.last_active_domain = sh_domain;
    (config, warnings)
}

/// f32 键解析（非数字/空 → None + warning；NaN/inf 透传——钳制归域 normalize）。
fn parse_f32_field(key: &str, value: &str, warnings: &mut Vec<String>) -> Option<f32> {
    match value.trim().parse::<f32>() {
        Ok(parsed) => Some(parsed),
        Err(_) => {
            warnings.push(format!(
                "配置值 {value:?} 不是数字（{key}），[段] 按未配置处理"
            ));
            None
        }
    }
}

/// [book] 四键齐 → ReaderPrefs；缺键 → warning + None（app 回落域缺省）。
fn reader_prefs(
    font_size: Option<f32>,
    line_height: Option<f32>,
    margin_ratio: Option<f32>,
    theme: Option<String>,
    warnings: &mut Vec<String>,
) -> Option<ReaderPrefs> {
    match (font_size, line_height, margin_ratio, theme) {
        (Some(font_size), Some(line_height), Some(margin_ratio), Some(theme)) => {
            Some(ReaderPrefs {
                font_size,
                line_height,
                margin_ratio,
                theme,
            })
        }
        _ => {
            warnings.push(String::from(
                "[book] 阅读四旋钮配置不完整，已回退域缺省（font_size/line_height/margin_ratio/theme 需齐备）",
            ));
            None
        }
    }
}

/// [tts] 两键齐 → TtsPrefs；缺键 → warning + None（app 回落域缺省）。
fn tts_prefs(
    rate: Option<f32>,
    volume: Option<f32>,
    warnings: &mut Vec<String>,
) -> Option<TtsPrefs> {
    match (rate, volume) {
        (Some(rate), Some(volume)) => Some(TtsPrefs { rate, volume }),
        _ => {
            warnings.push(String::from(
                "[tts] 朗读两旋钮配置不完整，已回退域缺省（rate/volume 需齐备）",
            ));
            None
        }
    }
}

/// u64 键解析（非数字/空/负号 → None + warning；与 parse_f32_field 同口径）。
fn parse_u64_field(key: &str, value: &str, warnings: &mut Vec<String>) -> Option<u64> {
    match value.trim().parse::<u64>() {
        Ok(parsed) => Some(parsed),
        Err(_) => {
            warnings.push(format!(
                "配置值 {value:?} 不是非负整数（{key}），[段] 按未配置处理"
            ));
            None
        }
    }
}

/// bool 键解析（TOML 裸 true/false，大小写不敏感；引号包裹宽容剥离去重后判）。
/// 非布尔 → None + warning（不猜 "1"/"yes" 等别名——单一事实源口径）。
fn parse_bool_field(key: &str, value: &str, warnings: &mut Vec<String>) -> Option<bool> {
    match value
        .trim()
        .trim_matches(['"', '\''])
        .trim()
        .to_ascii_lowercase()
        .as_str()
    {
        "true" => Some(true),
        "false" => Some(false),
        _ => {
            warnings.push(format!(
                "配置值 {value:?} 不是布尔（true/false）（{key}），[段] 按未配置处理"
            ));
            None
        }
    }
}

/// u32 键解析（非数字/空/负号 → None + warning；同 parse_u64_field 口径）。
fn parse_u32_field(key: &str, value: &str, warnings: &mut Vec<String>) -> Option<u32> {
    match value.trim().parse::<u32>() {
        Ok(parsed) => Some(parsed),
        Err(_) => {
            warnings.push(format!(
                "配置值 {value:?} 不是非负整数（{key}），[段] 按未配置处理"
            ));
            None
        }
    }
}

/// 当日分钟数键解析（0..=1439；超出=结构性非法，同非数字口径 → None + warning）。
fn parse_minutes_field(key: &str, value: &str, warnings: &mut Vec<String>) -> Option<u16> {
    match value.trim().parse::<u16>() {
        Ok(parsed) if parsed <= 1439 => Some(parsed),
        _ => {
            warnings.push(format!(
                "配置值 {value:?} 不是当日分钟数（0..=1439）（{key}），[段] 按未配置处理"
            ));
            None
        }
    }
}

/// [parental] 四键 → ParentalPrefs。缺键取 `q9_policy()` 终签默认值并各记
/// 一条 warning（透明披露取过默认的键；区别于 leak_sentinel 的键不齐即丢弃——
/// Q9 有签署的初始策略基线，家长控制语义上必须始终有一份完整策略）。
fn parental_prefs(
    enabled: Option<bool>,
    daily_limit_minutes: Option<u32>,
    weekend_start_minutes: Option<u16>,
    weekend_end_minutes: Option<u16>,
    warnings: &mut Vec<String>,
) -> ParentalPrefs {
    let policy = ParentalPrefs::q9_policy();
    let mut defaulted: Vec<&str> = Vec::new();
    let enabled = enabled.or_else(|| {
        defaulted.push("enabled");
        Some(policy.enabled)
    });
    let daily_limit_minutes = daily_limit_minutes.or_else(|| {
        defaulted.push("daily_limit_minutes");
        Some(policy.daily_limit_minutes)
    });
    let weekend_start_minutes = weekend_start_minutes.or_else(|| {
        defaulted.push("weekend_start_minutes");
        Some(policy.weekend_start_minutes)
    });
    let weekend_end_minutes = weekend_end_minutes.or_else(|| {
        defaulted.push("weekend_end_minutes");
        Some(policy.weekend_end_minutes)
    });
    let (
        Some(enabled),
        Some(daily_limit_minutes),
        Some(weekend_start_minutes),
        Some(weekend_end_minutes),
    ) = (
        enabled,
        daily_limit_minutes,
        weekend_start_minutes,
        weekend_end_minutes,
    )
    else {
        // 理论不可达：上面 or_else 已全部填齐；留显式失败禁静默残缺策略。
        warnings.push(String::from(
            "[parental] 策略装配内部错误（缺键未按终签默认值填充）",
        ));
        return policy;
    };
    if !defaulted.is_empty() {
        warnings.push(format!(
            "[parental] 键 {} 缺省，已取 Q9 终签初始策略值（00 §B.1）",
            defaulted.join("/")
        ));
    }
    ParentalPrefs {
        enabled,
        daily_limit_minutes,
        weekend_start_minutes,
        weekend_end_minutes,
    }
}

/// [leak_sentinel] 四键齐 → LeakSentinelPrefs（哨兵启用）；缺键 → warning +
/// None（哨兵不启动——显式失败，不用 07 建议值静默兜底）。
fn leak_sentinel_prefs(
    sample_interval_secs: Option<u64>,
    window_secs: Option<u64>,
    slope_limit_mib_per_hour: Option<u64>,
    cooldown_secs: Option<u64>,
    warnings: &mut Vec<String>,
) -> Option<LeakSentinelPrefs> {
    match (
        sample_interval_secs,
        window_secs,
        slope_limit_mib_per_hour,
        cooldown_secs,
    ) {
        (
            Some(sample_interval_secs),
            Some(window_secs),
            Some(slope_limit_mib_per_hour),
            Some(cooldown_secs),
        ) => Some(LeakSentinelPrefs {
            sample_interval_secs,
            window_secs,
            slope_limit_mib_per_hour,
            cooldown_secs,
        }),
        _ => {
            warnings.push(String::from(
                "[leak_sentinel] 泄漏哨兵配置不完整，哨兵不启动（sample_interval_secs/window_secs/slope_limit_mib_per_hour/cooldown_secs 需齐备）",
            ));
            None
        }
    }
}

/// 仅替换本批拥有的两个键；未知行与 Section 均保留，重复自有键收敛为一个。
fn update_appearance(source: &str, appearance: Appearance) -> String {
    let mode_line = format!("mode = \"{}\"", appearance.theme.as_str());
    let scale_line = format!("font_scale = {}", appearance.font_scale.as_str());
    let mut output = Vec::new();
    let mut in_theme = false;
    let mut seen_theme = false;
    let mut wrote_mode = false;
    let mut wrote_scale = false;

    for raw_line in source.lines() {
        let trimmed = raw_line.trim();
        if is_section_header(trimmed) {
            if in_theme {
                append_missing(
                    &mut output,
                    wrote_mode,
                    wrote_scale,
                    &mode_line,
                    &scale_line,
                );
            }
            in_theme = trimmed.eq_ignore_ascii_case("[theme]");
            seen_theme |= in_theme;
            wrote_mode = false;
            wrote_scale = false;
            output.push(raw_line.to_string());
            continue;
        }
        if in_theme {
            let content = trimmed.split('#').next().unwrap_or_default().trim();
            if let Some((key, _)) = content.split_once('=') {
                if key.trim().eq_ignore_ascii_case("mode") {
                    if !wrote_mode {
                        output.push(mode_line.clone());
                        wrote_mode = true;
                    }
                    continue;
                }
                if key.trim().eq_ignore_ascii_case("font_scale") {
                    if !wrote_scale {
                        output.push(scale_line.clone());
                        wrote_scale = true;
                    }
                    continue;
                }
            }
        }
        output.push(raw_line.to_string());
    }
    if in_theme {
        append_missing(
            &mut output,
            wrote_mode,
            wrote_scale,
            &mode_line,
            &scale_line,
        );
    }
    if !seen_theme {
        if !output.is_empty() && !output.last().is_some_and(|line| line.is_empty()) {
            output.push(String::new());
        }
        output.push("[theme]".to_string());
        output.push(mode_line);
        output.push(scale_line);
    }
    let mut result = output.join("\n");
    result.push('\n');
    result
}

fn append_missing(
    output: &mut Vec<String>,
    wrote_mode: bool,
    wrote_scale: bool,
    mode_line: &str,
    scale_line: &str,
) {
    if !wrote_mode {
        output.push(mode_line.to_string());
    }
    if !wrote_scale {
        output.push(scale_line.to_string());
    }
}

/// `[network] server_url` 重写：None=删除该键（去重收敛）；Some=原值行替换、
/// 缺键时插入到 `[network]` 段首键位；整节缺失且 Some=文末追加 `[network]` 节。
/// 其余行/节原文保留（与 update_appearance 同一不变量）。
fn update_network(source: &str, server_url: Option<&str>) -> String {
    let key_line = server_url.map(|url| format!("server_url = \"{url}\""));
    let mut output = Vec::new();
    let mut in_network = false;
    let mut seen_network = false;
    let mut wrote_key = false;

    for raw_line in source.lines() {
        let trimmed = raw_line.trim();
        if is_section_header(trimmed) {
            if in_network && !wrote_key {
                if let Some(line) = &key_line {
                    output.push(line.clone());
                    wrote_key = true;
                }
            }
            in_network = trimmed.eq_ignore_ascii_case("[network]");
            seen_network |= in_network;
            // wrote_key 不随节重置：重复 [network] 节（非法但宽容）时键仍收敛为一次。
            output.push(raw_line.to_string());
            continue;
        }
        if in_network {
            let content = trimmed.split('#').next().unwrap_or_default().trim();
            if let Some((key, _)) = content.split_once('=') {
                if key.trim().eq_ignore_ascii_case("server_url") {
                    if !wrote_key {
                        if let Some(line) = &key_line {
                            output.push(line.clone());
                            wrote_key = true;
                        }
                    }
                    continue;
                }
            }
        }
        output.push(raw_line.to_string());
    }
    if in_network && !wrote_key {
        if let Some(line) = &key_line {
            output.push(line.clone());
        }
    }
    if !seen_network {
        if let Some(line) = key_line {
            if !output.is_empty() && !output.last().is_some_and(|last| last.is_empty()) {
                output.push(String::new());
            }
            output.push("[network]".to_string());
            output.push(line);
        }
    }
    let mut result = output.join("\n");
    result.push('\n');
    result
}

fn is_section_header(line: &str) -> bool {
    line.starts_with('[') && line.ends_with(']')
}

/// 泛化键级重写：目标 Section 的键集合（键名 + 完整值行，值行格式由调用方定）。
/// 不变量与 update_appearance/update_network 同源：
/// - 段内已有键：首次出现替换为新行，后续重复行删除（键收敛为一次）；
/// - 段内缺键：追加到段尾（节切换/EOF 处），不插到段首——与既有 save 语义一致；
/// - 整节缺失：文末追加空行分隔 + 段头 + 全部键行；
/// - 其余行/节（含注释、未知键）原文保留；重复目标节（非法但宽容）键仍收敛为一次。
fn update_section(source: &str, section: &str, keys: &[(&str, String)]) -> String {
    let header = format!("[{section}]");
    let mut output = Vec::new();
    let mut in_section = false;
    let mut seen_section = false;
    // wrote 不随节重置：重复 [section] 节时键仍只写一次（同 update_network）。
    let mut wrote = vec![false; keys.len()];

    for raw_line in source.lines() {
        let trimmed = raw_line.trim();
        if is_section_header(trimmed) {
            if in_section {
                append_missing_section_keys(&mut output, &mut wrote, keys);
            }
            in_section = trimmed.eq_ignore_ascii_case(&header);
            seen_section |= in_section;
            output.push(raw_line.to_string());
            continue;
        }
        if in_section {
            let content = trimmed.split('#').next().unwrap_or_default().trim();
            if let Some((key, _)) = content.split_once('=') {
                if let Some(index) = keys
                    .iter()
                    .position(|(name, _)| name.eq_ignore_ascii_case(key.trim()))
                {
                    if !wrote[index] {
                        output.push(keys[index].1.clone());
                        wrote[index] = true;
                    }
                    continue;
                }
            }
        }
        output.push(raw_line.to_string());
    }
    if in_section {
        append_missing_section_keys(&mut output, &mut wrote, keys);
    }
    if !seen_section {
        if !output.is_empty() && !output.last().is_some_and(|line| line.is_empty()) {
            output.push(String::new());
        }
        output.push(header);
        for (_, line) in keys {
            output.push(line.clone());
        }
    }
    let mut result = output.join("\n");
    result.push('\n');
    result
}

fn append_missing_section_keys(
    output: &mut Vec<String>,
    wrote: &mut [bool],
    keys: &[(&str, String)],
) {
    for (index, (_, line)) in keys.iter().enumerate() {
        if !wrote[index] {
            output.push(line.clone());
            wrote[index] = true;
        }
    }
}

fn recover_interrupted_swap(path: &Path) -> Result<(), ConfigError> {
    let backup = backup_path(path);
    if !path.exists() && backup.exists() {
        fs::rename(&backup, path).map_err(|error| ConfigError::io("恢复备份配置", path, error))?;
    }
    Ok(())
}

fn write_recoverable(path: &Path, contents: &[u8]) -> Result<(), ConfigError> {
    let parent = path
        .parent()
        .ok_or_else(|| ConfigError::InvalidPath(path.to_path_buf()))?;
    fs::create_dir_all(parent).map_err(|error| ConfigError::io("创建配置目录", parent, error))?;

    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or_default();
    let temporary = path.with_extension(format!("toml.{}-{nanos}.tmp", std::process::id()));
    let write_result = (|| -> Result<(), ConfigError> {
        let mut file = fs::File::create(&temporary)
            .map_err(|error| ConfigError::io("创建临时配置", &temporary, error))?;
        io::Write::write_all(&mut file, contents)
            .map_err(|error| ConfigError::io("写入临时配置", &temporary, error))?;
        file.sync_all()
            .map_err(|error| ConfigError::io("同步临时配置", &temporary, error))?;
        Ok(())
    })();
    if let Err(error) = write_result {
        let _ = fs::remove_file(&temporary);
        return Err(error);
    }

    let backup = backup_path(path);
    if backup.exists() {
        fs::remove_file(&backup)
            .map_err(|error| ConfigError::io("清理旧配置备份", &backup, error))?;
    }
    if path.exists() {
        fs::rename(path, &backup).map_err(|error| ConfigError::io("备份现有配置", path, error))?;
    }
    if let Err(error) = fs::rename(&temporary, path) {
        if backup.exists() {
            let _ = fs::rename(&backup, path);
        }
        let _ = fs::remove_file(&temporary);
        return Err(ConfigError::io("替换配置文件", path, error));
    }
    if backup.exists() {
        fs::remove_file(&backup)
            .map_err(|error| ConfigError::io("清理配置备份", &backup, error))?;
    }
    Ok(())
}

fn backup_path(path: &Path) -> PathBuf {
    path.with_extension("toml.bak")
}

#[derive(Debug)]
pub enum ConfigError {
    InvalidPath(PathBuf),
    Io {
        action: &'static str,
        path: PathBuf,
        source: io::Error,
    },
}

impl ConfigError {
    fn io(action: &'static str, path: &Path, source: io::Error) -> Self {
        Self::Io {
            action,
            path: path.to_path_buf(),
            source,
        }
    }
}

impl fmt::Display for ConfigError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidPath(path) => write!(formatter, "配置路径无效：{}", path.display()),
            Self::Io {
                action,
                path,
                source,
            } => write!(formatter, "{action}失败（{}）：{source}", path.display()),
        }
    }
}

impl std::error::Error for ConfigError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::InvalidPath(_) => None,
            Self::Io { source, .. } => Some(source),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profile(root: &Path, name: &str) -> Profile {
        Profile::with_root(root, name).unwrap()
    }

    #[test]
    fn appearance_ids_and_indices_are_closed() {
        for (index, theme) in Theme::ALL.into_iter().enumerate() {
            assert_eq!(Theme::from_index(index as u32), theme);
            assert_eq!(Theme::parse(theme.as_str()), Some(theme));
        }
        for (index, scale) in FontScale::ALL.into_iter().enumerate() {
            assert_eq!(FontScale::from_index(index as u32), scale);
            assert_eq!(FontScale::parse(scale.as_str()), Some(scale));
        }
        assert_eq!(
            Appearance::from_selection(u32::MAX, u32::MAX),
            Appearance::default()
        );
    }

    #[test]
    fn save_reload_round_trip_preserves_unrelated_config() {
        let root = crate::tmp::unique("config-roundtrip");
        let profile = profile(&root, "dad");
        fs::create_dir_all(profile.dir()).unwrap();
        fs::write(
            profile.config_path(),
            "version = 5\n# 保留注释\n[network]\nserver_url = \"http://server:47850\"\n\n[theme]\nmode = \"Dark\" # old\nfont_scale = 1.0\naccent_color = \"#0ea5e9\"\n",
        )
        .unwrap();
        let mut store = ConfigStore::load(&profile).unwrap();
        let expected = Appearance {
            theme: Theme::Ocean,
            font_scale: FontScale::ExtraLarge,
        };
        store.save_appearance(expected).unwrap();
        let reloaded = ConfigStore::load(&profile).unwrap();
        assert_eq!(reloaded.config().appearance, expected);
        let source = fs::read_to_string(profile.config_path()).unwrap();
        assert!(source.contains("# 保留注释"));
        assert!(source.contains("server_url = \"http://server:47850\""));
        assert!(source.contains("accent_color = \"#0ea5e9\""));
        assert_eq!(source.matches("mode =").count(), 1);
        assert_eq!(source.matches("font_scale =").count(), 1);
    }

    #[test]
    fn profiles_have_independent_files_and_values() {
        let root = crate::tmp::unique("config-profile-isolation");
        let dad = profile(&root, "dad");
        let kid = profile(&root, "kid");
        let mut dad_store = ConfigStore::load(&dad).unwrap();
        let mut kid_store = ConfigStore::load(&kid).unwrap();
        dad_store
            .save_appearance(Appearance {
                theme: Theme::Ocean,
                font_scale: FontScale::ExtraLarge,
            })
            .unwrap();
        kid_store
            .save_appearance(Appearance {
                theme: Theme::Light,
                font_scale: FontScale::Small,
            })
            .unwrap();
        assert_ne!(dad.config_path(), kid.config_path());
        assert_eq!(
            ConfigStore::load(&dad).unwrap().config().appearance,
            Appearance {
                theme: Theme::Ocean,
                font_scale: FontScale::ExtraLarge,
            }
        );
        assert_eq!(
            ConfigStore::load(&kid).unwrap().config().appearance,
            Appearance {
                theme: Theme::Light,
                font_scale: FontScale::Small,
            }
        );
    }

    #[test]
    fn grandpa_defaults_large_without_creating_a_file() {
        let root = crate::tmp::unique("config-grandpa-default");
        let profile = profile(&root, "grandpa");
        let store = ConfigStore::load(&profile).unwrap();
        assert_eq!(store.config().appearance.font_scale, FontScale::Large);
        assert!(!profile.config_path().exists());
    }

    #[test]
    fn server_url_parses_from_network_section() {
        let root = crate::tmp::unique("config-server-parse");
        // 缺节同样为 None（先取独立 Profile，避免遮蔽 profile() 助手）
        assert_eq!(
            ConfigStore::load(&profile(&crate::tmp::unique("config-server-none"), "kid"))
                .unwrap()
                .config()
                .server_url,
            None
        );
        let profile = profile(&root, "dad");
        fs::create_dir_all(profile.dir()).unwrap();
        fs::write(
            profile.config_path(),
            "version = 5\n[network]\nserver_url = ' http://nas:47850 ' # trailing\n\n[theme]\nmode = \"Ocean\"\nfont_scale = 1.25\n",
        )
        .unwrap();
        let store = ConfigStore::load(&profile).unwrap();
        assert_eq!(
            store.config().server_url.as_deref(),
            Some("http://nas:47850"),
            "server_url 应去引号去空白解析（注释截断）"
        );
        // 空值按未配置处理（无默认地址兜底）
        fs::write(
            profile.config_path(),
            "[network]\nserver_url = \"\"\n[theme]\nmode = \"Dark\"\nfont_scale = 1.0\n",
        )
        .unwrap();
        assert_eq!(
            ConfigStore::load(&profile).unwrap().config().server_url,
            None
        );
    }

    #[test]
    fn save_server_url_round_trips_and_preserves_sections() {
        let root = crate::tmp::unique("config-server-roundtrip");
        let profile = profile(&root, "dad");
        fs::create_dir_all(profile.dir()).unwrap();
        fs::write(
            profile.config_path(),
            "version = 5\n[network]\nserver_url = \"http://old:47850\"\n\n[theme]\nmode = \"Ocean\"\nfont_scale = 1.25\n",
        )
        .unwrap();
        let mut store = ConfigStore::load(&profile).unwrap();
        store
            .save_server_url(Some("http://nas:47850".to_string()))
            .unwrap();
        let source = fs::read_to_string(profile.config_path()).unwrap();
        assert_eq!(source.matches("server_url =").count(), 1, "重复键应收敛");
        assert!(source.contains("server_url = \"http://nas:47850\""));
        assert!(source.contains("mode = \"Ocean\""));
        assert!(source.contains("font_scale = 1.25"));
        assert_eq!(
            ConfigStore::load(&profile)
                .unwrap()
                .config()
                .server_url
                .as_deref(),
            Some("http://nas:47850")
        );
        // 清除：键消失、其余键保留
        store.save_server_url(None).unwrap();
        let source = fs::read_to_string(profile.config_path()).unwrap();
        assert!(!source.contains("server_url"));
        assert!(source.contains("mode = \"Ocean\""));
        assert_eq!(
            ConfigStore::load(&profile).unwrap().config().server_url,
            None
        );
    }

    #[test]
    fn save_server_url_appends_missing_network_section() {
        let root = crate::tmp::unique("config-server-append");
        let profile = profile(&root, "dad");
        let mut store = ConfigStore::load(&profile).unwrap();
        store
            .save_server_url(Some("192.168.1.10".to_string()))
            .unwrap();
        let source = fs::read_to_string(profile.config_path()).unwrap();
        assert!(source.contains("[network]"), "缺节时应追加 [network] 节");
        assert!(source.contains("server_url = \"192.168.1.10\""));
        // 追加不得破坏 theme 段（save 后外观仍可读回）
        assert_eq!(
            ConfigStore::load(&profile).unwrap().config().appearance,
            store.config().appearance
        );
    }

    #[test]
    fn invalid_values_fall_back_with_visible_warnings() {
        let root = crate::tmp::unique("config-invalid-values");
        let profile = profile(&root, "dad");
        fs::create_dir_all(profile.dir()).unwrap();
        fs::write(
            profile.config_path(),
            "[theme]\nmode = \"System\"\nfont_scale = 3.0\ncustom = true\n",
        )
        .unwrap();
        let store = ConfigStore::load(&profile).unwrap();
        assert_eq!(store.config().appearance, Appearance::default());
        assert_eq!(store.warnings().len(), 2);
    }

    #[test]
    fn missing_theme_section_is_appended_without_dropping_other_sections() {
        let source = "version = 5\n[network]\nserver_url = \"http://server\"\n";
        let updated = update_appearance(
            source,
            Appearance {
                theme: Theme::Light,
                font_scale: FontScale::Large,
            },
        );
        assert!(updated.contains("[network]\nserver_url = \"http://server\""));
        assert!(updated.contains("[theme]\nmode = \"Light\"\nfont_scale = 1.25\n"));
    }

    #[test]
    fn interrupted_swap_recovers_last_complete_config() {
        let root = crate::tmp::unique("config-backup-recovery");
        let profile = profile(&root, "dad");
        let mut store = ConfigStore::load(&profile).unwrap();
        store
            .save_appearance(Appearance {
                theme: Theme::Light,
                font_scale: FontScale::Large,
            })
            .unwrap();
        fs::rename(profile.config_path(), backup_path(&profile.config_path())).unwrap();
        assert!(!profile.config_path().exists());
        let recovered = ConfigStore::load(&profile).unwrap();
        assert_eq!(recovered.config().appearance.theme, Theme::Light);
        assert!(profile.config_path().exists());
        assert!(!backup_path(&profile.config_path()).exists());
    }

    #[test]
    fn save_failure_is_returned_not_reported_as_success() {
        let root = crate::tmp::unique("config-save-failure");
        let blocking_file = root.join("not-a-directory");
        fs::write(&blocking_file, "file").unwrap();
        let profile = profile(&blocking_file, "dad");
        let mut store = ConfigStore::load(&profile).unwrap();
        assert!(store.save_appearance(Appearance::default()).is_err());
    }

    #[test]
    fn reader_section_parses_and_passes_theme_through_unvalidated() {
        let root = crate::tmp::unique("config-reader-parse");
        let profile = profile(&root, "dad");
        fs::create_dir_all(profile.dir()).unwrap();
        fs::write(
            profile.config_path(),
            "version = 5\n[book]\nfont_size = 18.5\nline_height = 1.4\nmargin_ratio = 0.1\ntheme = \"midnight\" # 未知主题键\n",
        )
        .unwrap();
        let store = ConfigStore::load(&profile).unwrap();
        let reader = store.config().reader.expect("四键齐应为 Some");
        assert_eq!(reader.font_size, 18.5);
        assert_eq!(reader.line_height, 1.4);
        assert_eq!(reader.margin_ratio, 0.1);
        // core 不复制域闭集：未知键原样透传（合法性归域 ReaderTheme::parse），
        // 且不产生 warning——值域裁决单一事实源在域层。
        assert_eq!(reader.theme, "midnight");
        assert!(store.warnings().is_empty(), "未知主题不应记 warning");
    }

    #[test]
    fn reader_section_incomplete_falls_back_with_warning() {
        let root = crate::tmp::unique("config-reader-incomplete");
        let profile = profile(&root, "dad");
        fs::create_dir_all(profile.dir()).unwrap();
        fs::write(
            profile.config_path(),
            "[book]\nfont_size = 18\nline_height = oops\n[tts]\nrate = 1.5\n",
        )
        .unwrap();
        let store = ConfigStore::load(&profile).unwrap();
        assert_eq!(
            store.config().reader,
            None,
            "缺键段应整体回退（app 侧用域缺省）"
        );
        assert_eq!(store.config().tts, None, "[tts] 缺 volume 键同理");
        let joined = store.warnings().join("\n");
        assert!(
            joined.contains("不是数字"),
            "非数字键应记 warning：{joined}"
        );
        assert!(
            joined.contains("阅读四旋钮配置不完整"),
            "段丢弃应记 warning：{joined}"
        );
        assert!(
            joined.contains("朗读两旋钮配置不完整"),
            "[tts] 缺键应记 warning：{joined}"
        );
    }

    #[test]
    fn shell_last_active_domain_parses_and_round_trips() {
        let root = crate::tmp::unique("config-shell-domain");
        // 段缺席 = None（静默，不产 warning——与 [leak_sentinel] 缺席同口径）。
        let none_profile = profile(&crate::tmp::unique("config-shell-none"), "kid");
        assert_eq!(
            ConfigStore::load(&none_profile)
                .unwrap()
                .config()
                .last_active_domain,
            None
        );
        let profile = profile(&root, "dad");
        fs::create_dir_all(profile.dir()).unwrap();
        fs::write(
            profile.config_path(),
            "version = 5\n[shell]\nlast_active_domain = \"video\" # 壳层恢复\n\n[theme]\nmode = \"Ocean\"\nfont_scale = 1.0\n",
        )
        .unwrap();
        let mut store = ConfigStore::load(&profile).unwrap();
        assert_eq!(
            store.config().last_active_domain.as_deref(),
            Some("video"),
            "[shell] 段应原样承接页面 id（词汇校验归壳层）"
        );
        assert!(store.warnings().is_empty(), "合法记录不应记 warning");
        // 保存（切域落盘）→ 重载 → 段内单键收敛、其余节保留。
        store.save_last_active_domain("books").unwrap();
        let reloaded = ConfigStore::load(&profile).unwrap();
        assert_eq!(
            reloaded.config().last_active_domain.as_deref(),
            Some("books"),
            "切域落盘后重载应读到新域"
        );
        let source = fs::read_to_string(profile.config_path()).unwrap();
        assert_eq!(
            source.matches("last_active_domain =").count(),
            1,
            "键应收敛为一次"
        );
        assert!(source.contains("mode = \"Ocean\""), "[theme] 节应原文保留");
        // 空串 = 清除记录（回落总览）。
        store.save_last_active_domain("  ").unwrap();
        assert_eq!(
            ConfigStore::load(&profile)
                .unwrap()
                .config()
                .last_active_domain,
            None,
            "空记录应按未记录处理"
        );
    }

    #[test]
    fn shell_empty_domain_value_warns_and_ignores() {
        let root = crate::tmp::unique("config-shell-empty");
        let profile = profile(&root, "dad");
        fs::create_dir_all(profile.dir()).unwrap();
        fs::write(
            profile.config_path(),
            "version = 5\n[shell]\nlast_active_domain = \"\"\n",
        )
        .unwrap();
        let store = ConfigStore::load(&profile).unwrap();
        assert_eq!(store.config().last_active_domain, None, "空值按未记录");
        let joined = store.warnings().join("\n");
        assert!(
            joined.contains("壳层域记录"),
            "空值应记 warning（透明披露）：{joined}"
        );
    }

    #[test]
    fn leak_sentinel_section_parses_when_complete() {
        let root = crate::tmp::unique("config-leak-sentinel-parse");
        let profile = profile(&root, "dad");
        fs::create_dir_all(profile.dir()).unwrap();
        fs::write(
            profile.config_path(),
            "version = 5\n[leak_sentinel]\nsample_interval_secs = 60\nwindow_secs = 1800\nslope_limit_mib_per_hour = 100\ncooldown_secs = 3600\n",
        )
        .unwrap();
        let store = ConfigStore::load(&profile).unwrap();
        assert_eq!(
            store.config().leak_sentinel,
            Some(LeakSentinelPrefs {
                sample_interval_secs: 60,
                window_secs: 1800,
                slope_limit_mib_per_hour: 100,
                cooldown_secs: 3600,
            }),
            "四键齐 → 哨兵启用"
        );
        assert!(store.warnings().is_empty(), "齐键不应记 warning");
    }

    #[test]
    fn leak_sentinel_absent_is_silent_and_partial_disables_with_warning() {
        // 段头缺席：静默 None（哨兵不启动，不是告警）
        let root = crate::tmp::unique("config-leak-sentinel-absent");
        let profile_absent = profile(&root, "dad");
        fs::create_dir_all(profile_absent.dir()).unwrap();
        fs::write(
            profile_absent.config_path(),
            "version = 5\n[theme]\nmode = \"Ocean\"\n",
        )
        .unwrap();
        let store = ConfigStore::load(&profile_absent).unwrap();
        assert_eq!(
            store.config().leak_sentinel,
            None,
            "无 [leak_sentinel] 段 → 哨兵不启动"
        );
        assert!(store.warnings().is_empty(), "缺席应静默");
        // 段头有而键不齐：warning + 不启动（非负整数字）
        let root = crate::tmp::unique("config-leak-sentinel-partial");
        let profile = profile(&root, "dad");
        fs::create_dir_all(profile.dir()).unwrap();
        fs::write(
            profile.config_path(),
            "[leak_sentinel]\nwindow_secs = 1800\nsample_interval_secs = soon\n",
        )
        .unwrap();
        let store = ConfigStore::load(&profile).unwrap();
        assert_eq!(store.config().leak_sentinel, None, "缺键段不启动");
        let joined = store.warnings().join("\n");
        assert!(
            joined.contains("不是非负整数"),
            "非整数值应记 warning：{joined}"
        );
        assert!(
            joined.contains("泄漏哨兵配置不完整"),
            "段丢弃应记 warning：{joined}"
        );
    }

    #[test]
    fn parental_q9_policy_defaults_match_signed_terms() {
        // 00 §B.1 Q9 终签（2026-11-27）：总开关默认关 + 60min/日 + 周末 10:00-21:00
        let policy = ParentalPrefs::q9_policy();
        assert!(!policy.enabled, "总开关默认关闭");
        assert_eq!(policy.daily_limit_minutes, 60, "初始 60min/日");
        assert_eq!(
            (policy.weekend_start_minutes, policy.weekend_end_minutes),
            (600, 1260),
            "周末时段 10:00-21:00（当日分钟数）"
        );
        // 生效口：段缺席 → 回落终签默认（自备默认值的唯一收口）
        let root = crate::tmp::unique("config-parental-fallback");
        let profile = profile(&root, "dad");
        fs::create_dir_all(profile.dir()).unwrap();
        let store = ConfigStore::load(&profile).unwrap();
        assert_eq!(store.config().parental, None, "段缺席=None");
        assert!(store.warnings().is_empty(), "缺席应静默");
        assert_eq!(
            store.config().parental_policy(),
            policy,
            "parental_policy() 缺席回落 q9_policy"
        );
    }

    #[test]
    fn parental_section_parses_when_complete() {
        let root = crate::tmp::unique("config-parental-parse");
        let profile = profile(&root, "dad");
        fs::create_dir_all(profile.dir()).unwrap();
        fs::write(
            profile.config_path(),
            "version = 5\n[parental]\nenabled = true\ndaily_limit_minutes = 90\nweekend_start_minutes = 540\nweekend_end_minutes = 1320\n",
        )
        .unwrap();
        let store = ConfigStore::load(&profile).unwrap();
        assert_eq!(
            store.config().parental,
            Some(ParentalPrefs {
                enabled: true,
                daily_limit_minutes: 90,
                weekend_start_minutes: 540,
                weekend_end_minutes: 1320,
            }),
            "四键齐 → 显式配置"
        );
        assert!(store.warnings().is_empty(), "齐键不应记 warning");
    }

    #[test]
    fn parental_partial_fills_signed_defaults_with_named_warning() {
        // 段头在场即显式配置：缺键取终签默认值，warning 点名缺了哪些键（透明披露）
        let root = crate::tmp::unique("config-parental-partial");
        let profile = profile(&root, "dad");
        fs::create_dir_all(profile.dir()).unwrap();
        fs::write(profile.config_path(), "[parental]\nenabled = true\n").unwrap();
        let store = ConfigStore::load(&profile).unwrap();
        assert_eq!(
            store.config().parental,
            Some(ParentalPrefs {
                enabled: true,
                daily_limit_minutes: 60,
                weekend_start_minutes: 600,
                weekend_end_minutes: 1260,
            }),
            "缺键取终签初始值而非丢弃整段"
        );
        let joined = store.warnings().join("\n");
        assert!(
            joined.contains("daily_limit_minutes")
                && joined.contains("weekend_start_minutes")
                && joined.contains("weekend_end_minutes"),
            "warning 应点名取过默认的键：{joined}"
        );
    }

    #[test]
    fn parental_invalid_values_fall_back_to_defaults_with_warning() {
        let root = crate::tmp::unique("config-parental-invalid");
        let profile = profile(&root, "dad");
        fs::create_dir_all(profile.dir()).unwrap();
        fs::write(
            profile.config_path(),
            "[parental]\nenabled = maybe\ndaily_limit_minutes = many\nweekend_start_minutes = 2000\n",
        )
        .unwrap();
        let store = ConfigStore::load(&profile).unwrap();
        assert_eq!(
            store.config().parental.unwrap(),
            ParentalPrefs::q9_policy(),
            "非法值各键回退终签默认（structural 非法≠丢弃整段）"
        );
        let joined = store.warnings().join("\n");
        assert!(
            joined.contains("不是布尔"),
            "非法 bool 应 warning：{joined}"
        );
        assert!(
            joined.contains("不是非负整数"),
            "非法 u32 应 warning：{joined}"
        );
        assert!(
            joined.contains("不是当日分钟数"),
            "越界分钟数应 warning：{joined}"
        );
    }

    #[test]
    fn save_parental_prefs_round_trips_and_preserves_sections() {
        let root = crate::tmp::unique("config-parental-roundtrip");
        let profile = profile(&root, "kid");
        fs::create_dir_all(profile.dir()).unwrap();
        fs::write(
            profile.config_path(),
            "version = 5\n# 保留注释\n[network]\nserver_url = \"http://nas:47850\"\n\n[parental]\nenabled = false # 旧值\ndaily_limit_minutes = 30\n",
        )
        .unwrap();
        let mut store = ConfigStore::load(&profile).unwrap();
        let expected = ParentalPrefs {
            enabled: true,
            daily_limit_minutes: 120,
            weekend_start_minutes: 480,
            weekend_end_minutes: 1200,
        };
        store.save_parental_prefs(expected).unwrap();
        let source = fs::read_to_string(profile.config_path()).unwrap();
        assert_eq!(source.matches("enabled =").count(), 1, "重复键应收敛");
        assert!(source.contains("enabled = true"));
        assert!(source.contains("daily_limit_minutes = 120"));
        assert!(source.contains("weekend_start_minutes = 480"));
        assert!(source.contains("weekend_end_minutes = 1200"));
        // 其余键/节原文保留
        assert!(source.contains("# 保留注释"));
        assert!(source.contains("server_url = \"http://nas:47850\""));
        let reloaded = ConfigStore::load(&profile).unwrap();
        assert_eq!(
            reloaded.config().parental,
            Some(expected),
            "重载后应读回新值"
        );
        assert!(
            reloaded.warnings().is_empty(),
            "save 后 warnings 清空；重载无 warning：{:?}",
            reloaded.warnings()
        );
    }

    #[test]
    fn save_parental_prefs_appends_missing_section() {
        let root = crate::tmp::unique("config-parental-append");
        let profile = profile(&root, "kid");
        let mut store = ConfigStore::load(&profile).unwrap();
        store
            .save_parental_prefs(ParentalPrefs {
                enabled: true,
                daily_limit_minutes: 60,
                weekend_start_minutes: 600,
                weekend_end_minutes: 1260,
            })
            .unwrap();
        let source = fs::read_to_string(profile.config_path()).unwrap();
        assert!(source.contains("[parental]"), "缺节时应追加 [parental] 节");
        assert!(source.contains("enabled = true"));
        let reloaded = ConfigStore::load(&profile).unwrap();
        assert!(
            reloaded.config().parental.unwrap().enabled,
            "追加节不得破坏 theme 段（外观仍可读回）"
        );
        assert_eq!(
            reloaded.config().appearance,
            store.config().appearance,
            "缺文件起步时 appearance 保持 Profile 缺省"
        );
    }

    #[test]
    fn save_reader_prefs_round_trips_and_preserves_sections() {
        let root = crate::tmp::unique("config-reader-roundtrip");
        let profile = profile(&root, "dad");
        fs::create_dir_all(profile.dir()).unwrap();
        fs::write(
            profile.config_path(),
            "version = 5\n# 保留注释\n[network]\nserver_url = \"http://nas:47850\"\n\n[tts]\nrate = 1.25\nvolume = 0.8\n\n[book]\nfont_size = 12 # 旧值\nline_height = 1.2\nmargin_ratio = 0.0\ntheme = \"light\"\n",
        )
        .unwrap();
        let mut store = ConfigStore::load(&profile).unwrap();
        let expected = ReaderPrefs {
            font_size: 24.0,
            line_height: 1.8,
            margin_ratio: 0.15,
            theme: "sepia".to_string(),
        };
        store.save_reader_prefs(expected.clone()).unwrap();
        let source = fs::read_to_string(profile.config_path()).unwrap();
        assert_eq!(source.matches("font_size =").count(), 1, "重复键应收敛");
        assert!(source.contains("font_size = 24"));
        assert!(source.contains("line_height = 1.8"));
        assert!(source.contains("margin_ratio = 0.15"));
        assert!(source.contains("theme = \"sepia\""));
        // 其余键/节原文保留
        assert!(source.contains("# 保留注释"));
        assert!(source.contains("server_url = \"http://nas:47850\""));
        assert!(source.contains("rate = 1.25"));
        assert!(source.contains("volume = 0.8"));
        assert_eq!(
            ConfigStore::load(&profile).unwrap().config().reader,
            Some(expected),
            "重载后应读回新值（[tts] 不受影响）"
        );
        assert!(
            store.config().tts.is_some(),
            "save_reader 不动内存 tts 快照"
        );
    }

    #[test]
    fn save_reader_and_tts_prefs_append_missing_sections() {
        let root = crate::tmp::unique("config-reader-tts-append");
        let profile = profile(&root, "dad");
        let mut store = ConfigStore::load(&profile).unwrap();
        store
            .save_reader_prefs(ReaderPrefs {
                font_size: 18.0,
                line_height: 1.6,
                margin_ratio: 0.05,
                theme: "dark".to_string(),
            })
            .unwrap();
        store
            .save_tts_prefs(TtsPrefs {
                rate: 1.0,
                volume: 0.6,
            })
            .unwrap();
        let source = fs::read_to_string(profile.config_path()).unwrap();
        assert!(source.contains("[book]"), "缺节时应追加 [book] 节");
        assert!(source.contains("font_size = 18"));
        assert!(source.contains("theme = \"dark\""));
        assert!(source.contains("[tts]"), "缺节时应追加 [tts] 节");
        assert!(source.contains("rate = 1"));
        assert!(source.contains("volume = 0.6"));
        let reloaded = ConfigStore::load(&profile).unwrap();
        assert_eq!(
            reloaded.config().reader.unwrap().font_size,
            18.0,
            "追加节不得破坏 theme 段（外观仍可读回）"
        );
        assert_eq!(
            reloaded.config().appearance,
            store.config().appearance,
            "缺文件起步时 appearance 保持 Profile 缺省"
        );
        assert_eq!(
            reloaded.config().tts,
            Some(TtsPrefs {
                rate: 1.0,
                volume: 0.6
            })
        );
    }

    #[test]
    fn save_tts_prefs_rewrites_only_its_own_keys() {
        let root = crate::tmp::unique("config-tts-rewrite");
        let profile = profile(&root, "dad");
        fs::create_dir_all(profile.dir()).unwrap();
        fs::write(
            profile.config_path(),
            "[book]\nfont_size = 20\nline_height = 1.5\nmargin_ratio = 0.1\ntheme = \"dark\"\n\n[tts]\nrate = 0.5\nvolume = 1.0\nvoice = \"custom\"\n",
        )
        .unwrap();
        let mut store = ConfigStore::load(&profile).unwrap();
        store
            .save_tts_prefs(TtsPrefs {
                rate: 2.0,
                volume: 0.0,
            })
            .unwrap();
        let source = fs::read_to_string(profile.config_path()).unwrap();
        assert!(source.contains("rate = 2"));
        assert!(source.contains("volume = 0"));
        // 同节未知键原文保留（不是本批拥有的键不删）
        assert!(source.contains("voice = \"custom\""));
        // [book] 段不动
        assert!(source.contains("font_size = 20"));
        assert_eq!(
            ConfigStore::load(&profile).unwrap().config().tts,
            Some(TtsPrefs {
                rate: 2.0,
                volume: 0.0
            })
        );
        assert!(
            store.config().reader.is_some(),
            "save_tts 不动内存 reader 快照"
        );
    }
}

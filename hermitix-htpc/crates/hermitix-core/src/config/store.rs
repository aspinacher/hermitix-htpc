// core config store + error (rule-22 split)
use super::parser::{
    default_source, parse_config, recover_interrupted_swap, remove_section_keys, update_appearance,
    update_bandwidth_limit, update_network, update_section, write_recoverable,
};
use super::prefs::*;
use crate::profile::Profile;
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq)]
pub struct Config {
    pub appearance: Appearance,
    /// 服务端地址（`[network] server_url`，本地偏好 carve-out；None=未配置——
    /// 反硬编码纪律：不落任何默认地址，缺省由设置页/发现流程显式提供）。
    pub server_url: Option<String>,
    /// ⑳轮（Q-P27）：下载限速（`[network] bandwidth_limit_kbps`，kbps；0=不限速；
    /// None=未配置 → 不限速）。**唯一持久化位置**（禁第二份真相）。
    pub download_bandwidth_limit_kbps: Option<u32>,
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
    /// 壳层最近活动**域内路由**（`[shell] last_route`，09 轮 · 05 §1.3「页栈只持久化
    /// `last_route`，回域时重建栈并落到该路由」；None=未记录 → 落该域**默认页**）。
    ///
    /// 与 `last_active_domain` **并存**：前者记「在哪个域」、本键记「在该域哪页」——
    /// 两个粒度是**两个事实**，合并会丢信息且破坏既有契约（不改动既有键语义）。
    /// 词汇合法性由壳层恢复时判定（域声明表），core 不预校验（禁复制词汇表）。
    pub last_route: Option<String>,
    /// 窗口尺寸（`[window]` 段 width/height；㊿+16轮 · 清单⑭「窗口 bounds 持久化」）。
    /// None=未记录 → 壳层用默认尺寸。**位置不在本键范围**（多屏范围校验待另一轮）。
    pub window_size: Option<WindowSize>,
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
            download_bandwidth_limit_kbps: None,
            reader: None,
            tts: None,
            leak_sentinel: None,
            parental: None,
            last_active_domain: None,
            last_route: None,
            window_size: None,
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

    /// 保存窗口尺寸（`[shell] width/height` 两键整节重写；㊿+16轮 · 清单⑭）。
    ///
    /// 口径：
    /// - **Some(size)** = 经 `WindowSize::normalized` 夹到合法区间后写入（**禁**越界尺寸落盘）；
    /// - **None** = **本次不落盘**（`update_section` 只做「替换/追加」，**不删键** → 删除语义
    ///   需专门的键删除函数，**登记下一轮**）；内存快照同步清空；
    /// - **位置不在本键范围**（多屏范围校验待落地）。
    pub fn save_window_size(&mut self, size: Option<WindowSize>) -> Result<(), ConfigError> {
        let normalized = size.and_then(|value| WindowSize::normalized(value.width, value.height));
        let Some(value) = normalized else {
            // 无合法尺寸 -> **删除**尺寸记录（㊿+17轮：补上轮登记的清除语义缺口；
            // 此前 update_section 只替换/追加、不删键 -> 删除需 remove_section_keys）。
            let updated = remove_section_keys(&self.source, "shell", &["width", "height"]);
            write_recoverable(&self.path, updated.as_bytes())?;
            self.source = updated;
            self.config.window_size = None;
            self.warnings.clear();
            return Ok(());
        };
        // `update_section` 的值必须是**完整值行**（键名 + 整行，格式由调用方定）。
        let pairs: Vec<(&str, String)> = vec![
            ("width", format!("width = {}", value.width)),
            ("height", format!("height = {}", value.height)),
        ];
        let updated = update_section(&self.source, "shell", &pairs);
        write_recoverable(&self.path, updated.as_bytes())?;
        self.source = updated;
        self.config.window_size = Some(value);
        self.warnings.clear();
        Ok(())
    }

    /// 保存壳层最近活动**域内路由**（`[shell] last_route` 单键重写；口径同
    /// save_last_active_domain：整节重写 + 原子落盘 + 内存推进）。
    ///
    /// 09 轮 · 05 §1.3「页栈只持久化 `last_route`，回域时重建栈并落到该路由」。
    /// 空串 = 清除记录（回域时落该域默认页），非空才落盘。词汇合法性不在本层校验。
    pub fn save_last_route(&mut self, route: &str) -> Result<(), ConfigError> {
        let trimmed = route.trim();
        let updated = update_section(
            &self.source,
            "shell",
            &[("last_route", format!("last_route = \"{}\"", trimmed))],
        );
        write_recoverable(&self.path, updated.as_bytes())?;
        self.source = updated;
        self.config.last_route = (!trimmed.is_empty()).then(|| trimmed.to_string());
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

    /// ⑳轮（Q-P27）：保存下载限速（`[network] bandwidth_limit_kbps`；None=清除该键）。
    ///
    /// 与 save_server_url 同构：先整体重写文本再原子落盘，成功后推进内存快照；
    /// 只动本键（`server_url` 原文保留）。
    pub fn save_download_bandwidth_limit_kbps(
        &mut self,
        kbps: Option<u32>,
    ) -> Result<(), ConfigError> {
        let updated = update_bandwidth_limit(&self.source, kbps);
        write_recoverable(&self.path, updated.as_bytes())?;
        self.source = updated;
        self.config.download_bandwidth_limit_kbps = kbps;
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
    pub fn io(action: &'static str, path: &Path, source: io::Error) -> Self {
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

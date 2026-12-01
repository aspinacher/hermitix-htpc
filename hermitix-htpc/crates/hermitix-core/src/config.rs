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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    pub appearance: Appearance,
    /// 服务端地址（`[network] server_url`，本地偏好 carve-out；None=未配置——
    /// 反硬编码纪律：不落任何默认地址，缺省由设置页/发现流程显式提供）。
    pub server_url: Option<String>,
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
        }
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
    for raw_line in source.lines() {
        let line = raw_line.trim();
        if is_section_header(line) {
            in_theme = line.eq_ignore_ascii_case("[theme]");
            in_network = line.eq_ignore_ascii_case("[network]");
            continue;
        }
        if !in_theme && !in_network {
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
    (config, warnings)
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
}

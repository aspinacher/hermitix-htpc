//! Profile 解析与物理路径唯一出口（02 §4.1/§5.2）。
//!
//! 生产解析顺序为 `--profile` / `--profile=<name>` → `HERMIT_PROFILE` → `dad`；
//! 数据根可用 `HERMITIX_DATA_HOME` 显式覆盖，便于便携开发与隔离测试。测试应优先
//! 使用 `Profile::with_root`，避免读写真实用户目录。

use std::ffi::OsString;
use std::fmt;
use std::path::{Path, PathBuf};

pub const DEFAULT_PROFILE: &str = "dad";
pub const DATA_HOME_ENV: &str = "HERMITIX_DATA_HOME";
pub const PROFILE_ENV: &str = "HERMIT_PROFILE";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Profile {
    name: String,
    data_root: PathBuf,
}

impl Profile {
    /// 从进程参数与环境解析当前 Profile。
    pub fn resolve() -> Result<Self, ProfileError> {
        let name = resolve_name(std::env::args_os().skip(1), std::env::var_os(PROFILE_ENV))?;
        Self::with_root(data_root()?, name)
    }

    /// 以显式数据根构造 Profile；这是测试与嵌入方的确定性入口。
    pub fn with_root(
        data_root: impl Into<PathBuf>,
        name: impl Into<String>,
    ) -> Result<Self, ProfileError> {
        let name = name.into();
        validate_name(&name)?;
        Ok(Self {
            name,
            data_root: data_root.into(),
        })
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn data_root(&self) -> &Path {
        &self.data_root
    }

    /// `%LOCALAPPDATA%/hermitix-htpc/profiles/<p>`（或对应平台数据根）。
    pub fn dir(&self) -> PathBuf {
        self.data_root.join("profiles").join(&self.name)
    }

    pub fn config_path(&self) -> PathBuf {
        self.dir().join("config.toml")
    }
}

/// 解析当前数据根，不回落到进程工作目录，避免误写仓库或安装目录。
pub fn data_root() -> Result<PathBuf, ProfileError> {
    if let Some(value) = std::env::var_os(DATA_HOME_ENV) {
        if !value.is_empty() {
            return Ok(PathBuf::from(value));
        }
    }

    #[cfg(windows)]
    let base = std::env::var_os("LOCALAPPDATA").filter(|value| !value.is_empty());
    #[cfg(not(windows))]
    let base = std::env::var_os("XDG_DATA_HOME")
        .filter(|value| !value.is_empty())
        .or_else(|| {
            std::env::var_os("HOME")
                .filter(|value| !value.is_empty())
                .map(|home| {
                    PathBuf::from(home)
                        .join(".local")
                        .join("share")
                        .into_os_string()
                })
        });

    base.map(|path| PathBuf::from(path).join("hermitix-htpc"))
        .ok_or(ProfileError::DataHomeUnavailable)
}

fn resolve_name(
    args: impl IntoIterator<Item = OsString>,
    env_name: Option<OsString>,
) -> Result<String, ProfileError> {
    let mut args = args.into_iter();
    let mut cli_name = None;
    while let Some(arg) = args.next() {
        if arg == "--profile" {
            let value = args.next().ok_or(ProfileError::MissingValue)?;
            if cli_name.is_some() {
                return Err(ProfileError::DuplicateArgument);
            }
            cli_name = Some(os_to_string(value)?);
            continue;
        }
        let text = os_to_string(arg.clone())?;
        if let Some(value) = text.strip_prefix("--profile=") {
            if cli_name.is_some() {
                return Err(ProfileError::DuplicateArgument);
            }
            if value.is_empty() {
                return Err(ProfileError::MissingValue);
            }
            cli_name = Some(value.to_string());
        }
    }

    let name = match cli_name {
        Some(name) => name,
        None => env_name
            .map(os_to_string)
            .transpose()?
            .unwrap_or_else(|| DEFAULT_PROFILE.to_string()),
    };
    validate_name(&name)?;
    Ok(name)
}

fn os_to_string(value: OsString) -> Result<String, ProfileError> {
    value.into_string().map_err(|_| ProfileError::NonUnicode)
}

fn validate_name(name: &str) -> Result<(), ProfileError> {
    let mut bytes = name.bytes();
    let valid_first = bytes
        .next()
        .map(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
        .unwrap_or(false);
    let valid_rest = bytes.all(|byte| {
        byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_')
    });
    if valid_first && valid_rest && name.len() <= 32 {
        Ok(())
    } else {
        Err(ProfileError::InvalidName(name.to_string()))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProfileError {
    InvalidName(String),
    MissingValue,
    DuplicateArgument,
    NonUnicode,
    DataHomeUnavailable,
}

impl fmt::Display for ProfileError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidName(name) => write!(
                formatter,
                "非法 Profile 名 {name:?}：须为 1～32 位小写 ASCII 字母、数字、'-' 或 '_'，且以字母或数字开头"
            ),
            Self::MissingValue => write!(formatter, "--profile 缺少名称"),
            Self::DuplicateArgument => write!(formatter, "--profile 只能指定一次"),
            Self::NonUnicode => write!(formatter, "Profile 参数必须是 UTF-8"),
            Self::DataHomeUnavailable => write!(
                formatter,
                "无法确定应用数据目录；请设置 HERMITIX_DATA_HOME 或平台用户数据目录"
            ),
        }
    }
}

impl std::error::Error for ProfileError {}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(values: &[&str]) -> Vec<OsString> {
        values.iter().map(OsString::from).collect()
    }

    #[test]
    fn cli_precedes_env_and_default_is_dad() {
        assert_eq!(
            resolve_name(args(&["--profile", "kid"]), Some(OsString::from("mom"))),
            Ok("kid".to_string())
        );
        assert_eq!(
            resolve_name(args(&["--profile=grandpa"]), None),
            Ok("grandpa".to_string())
        );
        assert_eq!(resolve_name(args(&[]), None), Ok("dad".to_string()));
        assert_eq!(
            resolve_name(args(&["--other", "value"]), Some(OsString::from("mom"))),
            Ok("mom".to_string())
        );
    }

    #[test]
    fn malformed_or_duplicate_arguments_are_rejected() {
        assert_eq!(
            resolve_name(args(&["--profile"]), None),
            Err(ProfileError::MissingValue)
        );
        assert_eq!(
            resolve_name(args(&["--profile="]), None),
            Err(ProfileError::MissingValue)
        );
        assert_eq!(
            resolve_name(args(&["--profile=dad", "--profile", "kid"]), None),
            Err(ProfileError::DuplicateArgument)
        );
    }

    #[test]
    fn profile_names_cannot_escape_the_profile_directory() {
        for invalid in [
            "",
            ".",
            "..",
            "../dad",
            "dad/kid",
            "dad\\kid",
            "Dad",
            "has space",
            "爷爷",
            "-dad",
            "a123456789012345678901234567890123",
        ] {
            assert!(
                Profile::with_root("unused", invalid).is_err(),
                "应拒绝 Profile 名 {invalid:?}"
            );
        }
        for valid in ["dad", "kid-2", "mom_dev", "0"] {
            assert!(Profile::with_root("unused", valid).is_ok());
        }
    }

    #[test]
    fn paths_are_scoped_under_the_selected_profile() {
        let profile = Profile::with_root("D:/data/hermitix-htpc", "kid").unwrap();
        assert_eq!(
            profile.dir(),
            PathBuf::from("D:/data/hermitix-htpc/profiles/kid")
        );
        assert_eq!(
            profile.config_path(),
            PathBuf::from("D:/data/hermitix-htpc/profiles/kid/config.toml")
        );
    }
}

//! Profile 解析与物理路径唯一出口（02 §4.1/§5.2）。
//!
//! 生产解析顺序为 `--profile` / `--profile=<name>` → `HERMIT_PROFILE` → `dad`；
//! 数据根可用 `HERMITIX_DATA_HOME` 显式覆盖，便于便携开发与隔离测试。测试应优先
//! 使用 `Profile::with_root`，避免读写真实用户目录。
//!
//! 家庭成员清单（Q1，05 §2.1「独立 Profile」终裁态）：编译期家庭词汇
//! （`FAMILY_MEMBERS`，同 hermitix-ui `pages::PAGES` 产品 IA 常量先例）∪ 磁盘
//! 已建 Profile 目录扫描——登录页成员列表数据源。`profile_registry.db`（02 §2.4
//! 根级注册表）持久化半步落地：清单面以零依赖目录扫描实现，`last_active_domain`
//! / kid 元信息待其生产消费者（域切换落盘 / 家长控制批次）随行，SQLite 化随
//! W4+ rusqlite 批激活（core 零依赖纪律优先，避免为幻觉消费面提前建库）。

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

/// 家庭成员编译期词汇（Q1，05 §2.1 终裁「独立 Profile」态；产品 IA 常量，
/// 同 `hermitix_ui::pages::PAGES` 先例——非用户数据，禁当作可配置业务清单）。
/// 行序即登录页成员列表展示序；`grandpa` 的外观预置在
/// `config::Config::for_profile`（font_scale=Large）。
pub const FAMILY_MEMBERS: &[&str] = &["dad", "kid", "mom", "grandpa"];

/// 成员条目（登录页成员列表数据行；UI 只读渲染，零行为）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FamilyMember {
    /// Profile 名（合法名，经 `Profile::with_root` 同名校验）。
    pub name: String,
    /// 磁盘上是否已有该 Profile 目录（false=未创建：点击进入将首建）。
    pub created: bool,
}

/// 家庭清单（Q1 登录页成员列表单一事实源）：编译期词汇全量（定序）∪ 磁盘
/// `profiles/` 下已建目录（去重、按名升序追加——家庭外的自定义 Profile 也可见，
/// 防「建了却不在列表里」的暗 Profile）。`profiles/` 缺席=全员未创建（非错误：
/// 首装即此态，目录由各写入方按需创建）。
pub fn family_members(data_root: &Path) -> Vec<FamilyMember> {
    let existing = existing_profile_names(&data_root.join("profiles"));
    let mut members: Vec<FamilyMember> = FAMILY_MEMBERS
        .iter()
        .map(|name| FamilyMember {
            name: (*name).to_string(),
            created: existing.iter().any(|entry| entry == name),
        })
        .collect();
    // 家庭外自定义 Profile 追加（existing 已升序；canonical 去重防双行）
    members.extend(
        existing
            .into_iter()
            .filter(|name| !FAMILY_MEMBERS.contains(&name.as_str()))
            .map(|name| FamilyMember {
                created: true,
                name,
            }),
    );
    members
}

/// 磁盘已建 Profile 名集合（合法名 + 目录型；升序）。读取失败/缺席=空集。
fn existing_profile_names(dir: &Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .filter_map(Result::ok)
        // 只收目录（文件/符号链接不当 Profile；file_type 不另做 Stat 探针）
        .filter(|entry| entry.file_type().map(|kind| kind.is_dir()).unwrap_or(false))
        .filter_map(|entry| entry.file_name().into_string().ok())
        // 非法名（../Dad/空格等）一律无视：与 Profile::with_root 同一校验口径
        .filter(|name| Profile::with_root("unused", name.clone()).is_ok())
        .collect();
    names.sort();
    names.dedup();
    names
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

    // —— 家庭成员清单（Q1 登录页成员列表数据源）——

    fn root_with_profiles(tmp: &Path, names: &[&str]) -> PathBuf {
        let root = tmp.join("data-home");
        for name in names {
            std::fs::create_dir_all(root.join("profiles").join(name)).unwrap();
        }
        root
    }

    #[test]
    fn family_members_keep_canonical_order_when_nothing_created() {
        let tmp = crate::tmp::unique("profile-family-empty");
        let root = root_with_profiles(&tmp, &[]);
        let members = family_members(&root);
        assert_eq!(
            members,
            vec![
                FamilyMember {
                    name: "dad".into(),
                    created: false
                },
                FamilyMember {
                    name: "kid".into(),
                    created: false
                },
                FamilyMember {
                    name: "mom".into(),
                    created: false
                },
                FamilyMember {
                    name: "grandpa".into(),
                    created: false
                },
            ],
            "首装态：编译期四词汇全量、全未创建（profiles/ 缺席非错误）"
        );
    }

    #[test]
    fn family_members_flag_created_and_append_extras_sorted() {
        let tmp = crate::tmp::unique("profile-family-mixed");
        let root = root_with_profiles(&tmp, &["kid", "zoe", "anna"]);
        // 非法目录名与文件不当 Profile（../Dad 攻击面 + 误建文件）
        std::fs::create_dir_all(root.join("profiles").join("Bad Name")).unwrap();
        std::fs::write(root.join("profiles").join("stray.txt"), b"x").unwrap();
        let members = family_members(&root);
        assert_eq!(
            members,
            vec![
                FamilyMember {
                    name: "dad".into(),
                    created: false
                },
                FamilyMember {
                    name: "kid".into(),
                    created: true
                },
                FamilyMember {
                    name: "mom".into(),
                    created: false
                },
                FamilyMember {
                    name: "grandpa".into(),
                    created: false
                },
                FamilyMember {
                    name: "anna".into(),
                    created: true
                },
                FamilyMember {
                    name: "zoe".into(),
                    created: true
                },
            ],
            "canonical 定序在前（kid 已建），非法/文件项剔除，自定义 Profile 升序追加"
        );
    }

    #[test]
    fn family_members_mark_all_created_without_duplicate_rows() {
        let tmp = crate::tmp::unique("profile-family-all");
        let root = root_with_profiles(&tmp, FAMILY_MEMBERS);
        let members = family_members(&root);
        assert_eq!(
            members.len(),
            FAMILY_MEMBERS.len(),
            "canonical 去重：不出现第二行"
        );
        assert!(members.iter().all(|member| member.created), "四词汇全已建");
    }
}

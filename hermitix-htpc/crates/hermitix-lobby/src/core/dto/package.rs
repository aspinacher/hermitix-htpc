use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// 包类型（ADR-011）。
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PackageKind {
    Emulator,
    Core,
    RomPack,
    Game,
    Tool,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TargetOs {
    Windows,
    Linux,
    Macos,
    Android,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TargetArch {
    X64,
    Arm64,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ReleaseChannel {
    Stable,
    Beta,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PkgFormat {
    Zip,
    TarGz,
    AppImage,
    Apk,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PackageDto {
    pub id: Uuid,
    pub name: String,
    pub kind: PackageKind,
    pub license: String,
    pub publisher: Option<String>,
    pub homepage: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ReleaseDto {
    pub id: Uuid,
    pub package_id: Uuid,
    pub version: String,
    pub channel: ReleaseChannel,
    pub os: TargetOs,
    pub arch: TargetArch,
    pub format: PkgFormat,
    pub sha256: String,
    pub size: u64,
    pub url: String,
    pub min_app_version: Option<String>,
    pub published_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CatalogQuery {
    pub os: TargetOs,
    pub arch: TargetArch,
    pub channel: Option<ReleaseChannel>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn os_arch_format_serialize_snake_case() {
        assert_eq!(
            serde_json::to_string(&TargetOs::Macos).unwrap(),
            String::from("\"macos\"")
        );
        assert_eq!(
            serde_json::to_string(&TargetArch::X64).unwrap(),
            String::from("\"x64\"")
        );
        assert_eq!(
            serde_json::to_string(&PkgFormat::TarGz).unwrap(),
            String::from("\"tar_gz\"")
        );
    }
}

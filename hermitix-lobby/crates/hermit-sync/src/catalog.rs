//! Package Catalog 客户端（T-E7-04）：OS/arch 检测、清单获取与过滤。

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PackageInfo {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub license: String,
    pub publisher: Option<String>,
    pub homepage: Option<String>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReleaseInfo {
    pub id: String,
    pub package_id: String,
    pub version: String,
    pub channel: String,
    pub os: String,
    pub arch: String,
    pub format: String,
    pub sha256: String,
    pub size: u64,
    pub url: String,
    pub min_app_version: Option<String>,
    pub published_at: String,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogResponse {
    pub packages: Vec<PackageInfo>,
    pub releases: Vec<ReleaseInfo>,
}

/// 当前 OS 标识（与服务端 catalog 过滤对齐）。
pub fn current_os() -> &'static str {
    match std::env::consts::OS {
        "windows" => "windows",
        "macos" => "macos",
        "linux" => "linux",
        "android" => "android",
        _ => "unknown",
    }
}

/// 当前 CPU 架构标识。
pub fn current_arch() -> &'static str {
    match std::env::consts::ARCH {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        _ => "unknown",
    }
}

/// 获取 catalog 并按 OS/arch 过滤。
pub fn fetch_catalog(base: &str, token: &str) -> Result<CatalogResponse, String> {
    let url = format!(
        "{}/api/catalog/packages?os={}&arch={}",
        base.trim_end_matches('/'),
        current_os(),
        current_arch()
    );
    let resp = reqwest::blocking::Client::new()
        .get(&url)
        .bearer_auth(token)
        .send()
        .map_err(|e| format!("catalog fetch: {e}"))?;
    resp.error_for_status()
        .map_err(|e| format!("catalog status: {e}"))?
        .json::<CatalogResponse>()
        .map_err(|e| format!("catalog parse: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn current_os_is_valid() {
        let os = current_os();
        assert!(os == "windows" || os == "macos" || os == "linux" || os == "android");
    }

    #[test]
    fn current_arch_is_valid() {
        let arch = current_arch();
        assert!(arch == "x64" || arch == "arm64");
    }

    #[test]
    fn catalog_deserializes() {
        let json = r#"{"packages":[{"id":"p1","name":"RetroArch","kind":"emulator","license":"GPL-3.0","publisher":"libretro","homepage":"https://retroarch.com"}],"releases":[{"id":"r1","packageId":"p1","version":"1.20.0","channel":"stable","os":"windows","arch":"x64","format":"zip","sha256":"abc","size":200000000,"url":"https://dl.example.com/ra.zip","minAppVersion":null,"publishedAt":"2026-01-01"}]}"#;
        let c: CatalogResponse = serde_json::from_str(json).unwrap();
        assert_eq!(c.packages.len(), 1);
        assert_eq!(c.releases.len(), 1);
        assert_eq!(c.packages[0].name, "RetroArch");
    }
}

//! 模拟器注册表客户端（T：服务端按 OS/arch 维护集成定义）。
//! 用法：客户端启动后按本机平台拉取模板，用 exeHints 探测本机安装并建档。
//! M2 拍平：`fetch_templates` 改 async（AuthAdapter net 化）；纯函数 1:1。
use crate::client::AuthAdapter;
use serde::Deserialize;

#[derive(Debug, Clone, Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EmulatorTemplateRow {
    pub id: String,
    pub name: String,
    pub system: String,
    /// backend id：retroarch / standalone（对应客户端 BackendRegistry）
    pub backend: String,
    pub os: String,
    pub arch: String,
    pub args_template: String,
    pub rom_extensions: String,
    pub launch_mode: String,
    /// 本平台常见安装路径提示（服务端下发）
    pub exe_hints: Vec<String>,
    /// libretro 核心扩展名（.dll/.so/.dylib），standalone 为 null
    pub core_ext: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct TemplatesResponse {
    #[serde(default)]
    templates: Vec<EmulatorTemplateRow>,
}

/// 当前平台标识（与服务端模板 os/arch 对齐）。
pub fn platform_os() -> &'static str {
    match std::env::consts::OS {
        "windows" => "windows",
        "macos" => "macos",
        "linux" => "linux",
        _ => "unknown",
    }
}

pub fn platform_arch() -> &'static str {
    match std::env::consts::ARCH {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        _ => "unknown",
    }
}

/// 拉取本平台的模拟器模板（服务端按 os/arch 过滤）。
pub async fn fetch_templates(
    client: &AuthAdapter,
    token: &str,
) -> Result<Vec<EmulatorTemplateRow>, crate::core::HermitError> {
    let path = format!(
        "/api/emulators/templates?os={}&arch={}",
        platform_os(),
        platform_arch()
    );
    let resp: TemplatesResponse = client.get_json(&path, token).await?;
    Ok(resp.templates)
}

/// 用模板 exeHints 探测本机安装（返回第一个存在的可执行路径）。
pub fn probe_executable(hints: &[String]) -> Option<String> {
    for h in hints {
        let p = std::path::Path::new(h);
        if p.exists() {
            return Some(String::from(h));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn platform_ids_valid() {
        let os = platform_os();
        assert!(os == "windows" || os == "macos" || os == "linux" || os == "unknown");
        let arch = platform_arch();
        assert!(arch == "x64" || arch == "arm64" || arch == "unknown");
    }

    #[test]
    fn templates_response_parses() {
        let json = r#"{"templates":[{"id":"tpl-ra-win","name":"RetroArch","system":"多系统","backend":"retroarch","os":"windows","arch":"x64","argsTemplate":"-L {core} {rom}","romExtensions":"zip;nes","launchMode":"retroarch","exeHints":["C:/Program Files/RetroArch/retroarch.exe"],"coreExt":".dll"}]}"#;
        let resp: TemplatesResponse = serde_json::from_str(json).unwrap();
        assert_eq!(resp.templates.len(), 1);
        assert_eq!(resp.templates[0].backend, "retroarch");
        assert_eq!(resp.templates[0].core_ext.as_deref(), Some(".dll"));
        assert_eq!(resp.templates[0].exe_hints.len(), 1);
    }

    #[test]
    fn probe_returns_none_for_missing() {
        assert!(probe_executable(&[String::from("Z:/nope/never.exe")]).is_none());
        assert!(probe_executable(&[]).is_none());
    }

    #[test]
    fn probe_finds_existing() {
        let exe =
            hermitix_core::tmp::dir().join(format!("hermit-probe-{}.exe", std::process::id()));
        std::fs::write(&exe, b"x").unwrap();
        let hit = probe_executable(&[
            String::from("Z:/nope.exe"),
            exe.to_string_lossy().to_string(),
        ]);
        assert!(hit.is_some());
        let _ = std::fs::remove_file(&exe);
    }
}

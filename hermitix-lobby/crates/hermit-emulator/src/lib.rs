//! 模拟器档案与安全启动（ADR-003）：白名单模板引擎、argv 启动器、自动发现、游玩记录。
use std::collections::HashMap;

pub mod backend;
pub mod launcher;
pub mod libretro;
pub mod retroarch;
pub mod standalone;

/// 模拟器档案（客户端本机实例，emulator_profiles 表）。
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EmulatorProfile {
    pub id: String,
    pub name: String,
    pub system: String,
    pub os: String,
    pub executable_path: String,
    pub args_template: String,
    pub rom_extensions: Vec<String>,
    pub launch_mode: String,
}

/// 白名单变量（ADR-003）：模板中只允许这些占位符。
pub const WHITELIST: &[&str] = &["rom", "core", "config", "bios", "save"];

/// 参数模板展开（T-E6-02）：先按空白/引号切分为 argv 骨架，再替换白名单变量。
/// 带引号的参数替换后仍保持为单一 argv 元素（含空格/中文路径安全）。
pub fn expand_args_template(
    template: &str,
    vars: &HashMap<String, String>,
) -> Result<Vec<String>, String> {
    let mut argv: Vec<String> = Vec::new();
    let mut chars = template.chars().peekable();
    loop {
        while matches!(chars.peek(), Some(c) if c.is_whitespace()) {
            chars.next();
        }
        if chars.peek().is_none() {
            break;
        }
        let mut arg = String::new();
        let quoted = matches!(chars.peek(), Some('"'));
        if quoted {
            chars.next();
            while let Some(c) = chars.next() {
                if c == '"' {
                    break;
                }
                if c == '\\' {
                    if let Some(n) = chars.next() {
                        arg.push(n);
                    }
                } else {
                    arg.push(c);
                }
            }
        } else {
            while let Some(c) = chars.peek() {
                if c.is_whitespace() {
                    break;
                }
                arg.push(*c);
                chars.next();
            }
        }
        argv.push(substitute(&arg, vars)?);
    }
    Ok(argv)
}

fn substitute(token: &str, vars: &HashMap<String, String>) -> Result<String, String> {
    let mut out = String::new();
    let mut chars = token.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '{' {
            out.push(c);
            continue;
        }
        let mut name = String::new();
        let mut closed = false;
        for n in chars.by_ref() {
            if n == '}' {
                closed = true;
                break;
            }
            name.push(n);
        }
        if !closed {
            return Err(String::from("模板中存在未闭合的 {"));
        }
        if !WHITELIST.contains(&name.as_str()) {
            return Err(format!("非法变量 {{ {name} }}：白名单外"));
        }
        match vars.get(&name) {
            Some(v) => out.push_str(v),
            None => return Err(format!("缺少变量值：{name}")),
        }
    }
    Ok(out)
}

/// 自动发现结果（T-E6-05）。
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscoveredEmulator {
    pub name: String,
    pub exe: String,
    pub suggested_args_template: String,
    pub rom_extensions: Vec<String>,
    pub system_hint: String,
}

/// 常见安装路径探测（Windows 优先；找到即返回建议档案）。
pub fn discover() -> Vec<DiscoveredEmulator> {
    let mut out: Vec<DiscoveredEmulator> = Vec::new();
    let candidates: &[(&str, &str, &str, &[&str], &str)] = &[
        (
            "RetroArch",
            "retroarch.exe",
            "{rom}",
            &["zip", "7z", "nes", "sfc", "smc", "gb", "gbc", "gba", "md", "n64"],
            "多系统",
        ),
        (
            "Mesen",
            "Mesen.exe",
            "{rom}",
            &["nes", "fds", "gb", "gbc", "sms", "gg"],
            "NES/GB/SMS",
        ),
        (
            "MAME",
            "mame.exe",
            "{rom}",
            &["zip", "7z"],
            "街机",
        ),
        (
            "PCSX2",
            "pcsx2.exe",
            "{rom}",
            &["iso", "cue", "chd"],
            "PS2",
        ),
        (
            "Dolphin",
            "Dolphin.exe",
            "{rom}",
            &["iso", "rvz", "wbfs"],
            "Wii/GC",
        ),
    ];
    let bases: Vec<String> = vec![
        std::env::var("APPDATA").unwrap_or_default(),
        std::env::var("LOCALAPPDATA").unwrap_or_default(),
        String::from("C:\\Program Files"),
        String::from("C:\\Program Files (x86)"),
        std::env::var("ProgramW6432").unwrap_or_default(),
    ];
    for (name, exe_file, template, exts, system_hint) in candidates {
        for base in &bases {
            if base.is_empty() {
                continue;
            }
            let p = std::path::Path::new(base).join(name).join(exe_file);
            if p.exists() {
                out.push(DiscoveredEmulator {
                    name: String::from(*name),
                    exe: p.to_string_lossy().to_string(),
                    suggested_args_template: String::from(*template),
                    rom_extensions: exts.iter().map(|s| String::from(*s)).collect(),
                    system_hint: String::from(*system_hint),
                });
                break;
            }
        }
    }
    out
}

/// 聚合所有 backend 的自动发现（框架入口；新增集成自动生效）。
pub fn discover_all() -> Vec<crate::backend::BackendSuggestion> {
    crate::backend::BackendRegistry::with_defaults().discover_all()
}

//! RetroArch 统一模拟器后端（T：NES 等系统经 RetroArch + libretro core 管理）。
//! 一个前端（RetroArch）+ 每系统一个核心（nestopia/snes9x/mgba...）。
//! 启动模板：-L {core} {rom}。

use std::path::{Path, PathBuf};

/// 系统 → 候选核心文件名（按优先级；平台后缀按需拼接）。
pub const SYSTEM_CORES: &[(&str, &[&str])] = &[
    (
        "NES",
        &["nestopia_libretro", "mesen_libretro", "fceumm_libretro"],
    ),
    (
        "Famicom",
        &["nestopia_libretro", "mesen_libretro", "fceumm_libretro"],
    ),
    ("SNES", &["snes9x_libretro", "bsnes_libretro"]),
    ("GB", &["gambatte_libretro", "sameboy_libretro"]),
    ("GBA", &["mgba_libretro", "vba_next_libretro"]),
    ("SMS", &["picodrive_libretro", "genesis_plus_gx_libretro"]),
    ("MD", &["genesis_plus_gx_libretro", "picodrive_libretro"]),
    (
        "N64",
        &["mupen64plus_next_libretro", "parallel_n64_libretro"],
    ),
    ("PS1", &["pcsx_rearmed_libretro", "swanstation_libretro"]),
    ("街机", &["fbneo_libretro", "mame2003_plus_libretro"]),
    ("Arcade", &["fbneo_libretro", "mame2003_plus_libretro"]),
];

/// 核心 libretro 文件扩展名（按平台）。
#[cfg(target_os = "windows")]
pub const CORE_EXT: &str = ".dll";
#[cfg(target_os = "macos")]
pub const CORE_EXT: &str = ".dylib";
#[cfg(all(unix, not(target_os = "macos")))]
pub const CORE_EXT: &str = ".so";

/// 系统 → 核心基础名。
pub fn system_to_core_base(system: &str) -> Vec<&'static str> {
    let s = system.trim();
    for (name, cores) in SYSTEM_CORES {
        if name.eq_ignore_ascii_case(s) {
            return cores.to_vec();
        }
    }
    Vec::new()
}

/// RetroArch cores 目录候选位置（相对 exe 或标准用户目录）。
pub fn cores_dir_candidates(exe: &Path) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    if let Some(parent) = exe.parent() {
        out.push(parent.join("cores"));
        out.push(parent.parent().map(|p| p.join("cores")).unwrap_or_default());
    }
    if let Some(appdata) = std::env::var_os("APPDATA") {
        out.push(Path::new(&appdata).join("RetroArch").join("cores"));
    }
    out.into_iter()
        .filter(|p| !p.as_os_str().is_empty())
        .collect()
}

/// 在 cores 目录里为指定系统解析可用核心路径（按优先级返回第一个存在的）。
pub fn resolve_core(cores_dir: &Path, system: &str) -> Option<PathBuf> {
    for base in system_to_core_base(system) {
        let candidate = cores_dir.join(format!("{base}{CORE_EXT}"));
        if candidate.exists() {
            return Some(candidate);
        }
    }
    None
}

/// 枚举 cores 目录中实际存在的核心 → 可建的系统档案列表。
pub fn detect_retroarch_systems(exe: &Path) -> Vec<(String, String)> {
    // 返回 (system, core_path)
    let mut out: Vec<(String, String)> = Vec::new();
    for dir in cores_dir_candidates(exe) {
        if !dir.exists() {
            continue;
        }
        for (system, bases) in SYSTEM_CORES {
            if out.iter().any(|(s, _)| s == system) {
                continue;
            }
            for base in *bases {
                let candidate = dir.join(format!("{base}{CORE_EXT}"));
                if candidate.exists() {
                    out.push((
                        String::from(*system),
                        candidate.to_string_lossy().to_string(),
                    ));
                    break;
                }
            }
        }
        if !out.is_empty() {
            break;
        }
    }
    out
}

/// RetroArch 档案参数模板。
pub const RETROARCH_TEMPLATE: &str = "-L {core} {rom}";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nes_maps_to_nestopia_first() {
        let cores = system_to_core_base("NES");
        assert_eq!(cores[0], "nestopia_libretro");
        let cores2 = system_to_core_base("nes");
        assert_eq!(cores2[0], "nestopia_libretro");
    }

    #[test]
    fn arcade_maps_to_fbneo() {
        assert_eq!(system_to_core_base("街机")[0], "fbneo_libretro");
        assert_eq!(system_to_core_base("Arcade")[0], "fbneo_libretro");
    }

    #[test]
    fn unknown_system_empty() {
        assert!(system_to_core_base("Dreamcast").is_empty());
    }

    #[test]
    fn resolve_core_from_temp_dir() {
        let dir = hermitix_core::tmp::dir().join(format!("hermit-core-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let core = dir.join(format!("nestopia_libretro{CORE_EXT}"));
        std::fs::write(&core, b"core").unwrap();
        let resolved = resolve_core(&dir, "NES").expect("core should resolve");
        assert!(resolved.to_string_lossy().contains("nestopia_libretro"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn template_uses_core_var() {
        assert_eq!(RETROARCH_TEMPLATE, "-L {core} {rom}");
    }
}

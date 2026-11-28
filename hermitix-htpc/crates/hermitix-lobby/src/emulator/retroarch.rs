//! RetroArch backend（libretro）：按系统解析 -L core。

use crate::emulator::backend::{BackendSuggestion, EmulatorBackend};
use crate::emulator::libretro;
use std::collections::HashMap;

pub struct RetroArchBackend;

impl EmulatorBackend for RetroArchBackend {
    fn id(&self) -> &'static str {
        "retroarch"
    }
    fn display_name(&self) -> &'static str {
        "RetroArch"
    }

    fn detect(&self) -> Vec<BackendSuggestion> {
        // 复用已有安装发现：先找 RetroArch 本体
        let found = crate::emulator::discover();
        let ra = match found.into_iter().find(|d| d.name == "RetroArch") {
            Some(d) => d,
            None => return Vec::new(),
        };
        // 按已安装核心逐系统生成建议
        libretro::detect_retroarch_systems(std::path::Path::new(&ra.exe))
            .into_iter()
            .map(|(system, _core_path)| BackendSuggestion {
                backend: String::from("retroarch"),
                name: format!("RetroArch ({system})"),
                executable_path: ra.exe.clone(),
                args_template: String::from(libretro::RETROARCH_TEMPLATE),
                rom_extensions: vec![
                    String::from("zip"),
                    String::from("nes"),
                    String::from("fds"),
                    String::from("sfc"),
                    String::from("smc"),
                    String::from("gb"),
                    String::from("gbc"),
                    String::from("gba"),
                    String::from("md"),
                    String::from("n64"),
                    String::from("z64"),
                ],
                system,
            })
            .collect()
    }

    fn build_launch(
        &self,
        executable_path: &str,
        args_template: &str,
        system: &str,
        rom: &str,
        extra_vars: &HashMap<String, String>,
    ) -> Result<Vec<String>, String> {
        // 解析 core：extra_vars 显式指定 > 按系统在 cores 目录解析
        let core = if let Some(c) = extra_vars.get("core") {
            std::path::PathBuf::from(c)
        } else {
            let exe = std::path::Path::new(executable_path);
            libretro::cores_dir_candidates(exe)
                .iter()
                .find_map(|dir| libretro::resolve_core(dir, system))
                .ok_or_else(|| {
                    format!("未找到 {system} 的 libretro 核心（请安装到 RetroArch cores 目录）")
                })?
        };
        let mut vars = extra_vars.clone();
        vars.entry(String::from("core"))
            .or_insert_with(|| core.to_string_lossy().to_string());
        vars.entry(String::from("rom"))
            .or_insert_with(|| String::from(rom));
        crate::emulator::expand_args_template(args_template, &vars)
    }
}

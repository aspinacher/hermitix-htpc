//! Standalone backend：独立模拟器通用直启（{rom} 模板直传）。
//! 覆盖 Mesen / MAME / PCSX2 / Dolphin /rpcs3 等一切"exe + 参数模板"形态。

use crate::emulator::backend::{BackendSuggestion, EmulatorBackend};
use std::collections::HashMap;

pub struct StandaloneBackend;

impl EmulatorBackend for StandaloneBackend {
    fn id(&self) -> &'static str {
        "standalone"
    }
    fn display_name(&self) -> &'static str {
        "独立模拟器"
    }

    fn detect(&self) -> Vec<BackendSuggestion> {
        crate::emulator::discover()
            .into_iter()
            .filter(|d| d.name != "RetroArch")
            .map(|d| BackendSuggestion {
                backend: String::from("standalone"),
                name: d.name,
                executable_path: d.exe,
                args_template: d.suggested_args_template,
                rom_extensions: d.rom_extensions,
                system: d.system_hint,
            })
            .collect()
    }

    fn build_launch(
        &self,
        _executable_path: &str,
        args_template: &str,
        _system: &str,
        rom: &str,
        extra_vars: &HashMap<String, String>,
    ) -> Result<Vec<String>, String> {
        let mut vars = extra_vars.clone();
        vars.entry(String::from("rom"))
            .or_insert_with(|| String::from(rom));
        crate::emulator::expand_args_template(args_template, &vars)
    }
}

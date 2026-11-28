//! 通用模拟器集成框架（T：可插拔 backend，不止 RetroArch）。
//!
//! 每种模拟器形态实现一个 backend：
//! - RetroArch（libretro 前端 + 核心，按系统映射 core）
//! - Standalone（独立模拟器：Mesen/MAME/PCSX2/Dolphin…直接 {rom} 启动）
//! - 未来：Steam Forwarder（steam://run）、Web emu 等
//!
//! 新增集成 = 实现 EmulatorBackend + 在 register_default 里追加一行。

use crate::emulator::launcher::LaunchRequest;
use std::collections::HashMap;
use std::path::Path;

/// backend 提供的安装建议（驱动"自动发现"与建档）。
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackendSuggestion {
    /// backend id，如 "retroarch" / "standalone"
    pub backend: String,
    /// 显示名，如 "RetroArch (NES)"
    pub name: String,
    pub executable_path: String,
    pub args_template: String,
    pub rom_extensions: Vec<String>,
    pub system: String,
}

/// backend trait：所有模拟器集成的统一接口。
pub trait EmulatorBackend: Send + Sync {
    /// 稳定 id（写入 emulator_profiles.launch_mode）。
    fn id(&self) -> &'static str;
    /// 显示名。
    fn display_name(&self) -> &'static str;

    /// 扫描本机安装，返回建档建议。
    fn detect(&self) -> Vec<BackendSuggestion>;

    /// 由档案 + ROM 组装启动请求。
    /// vars 里已含 rom；backend 可补充 core/config 等派生变量。
    fn build_launch(
        &self,
        executable_path: &str,
        args_template: &str,
        system: &str,
        rom: &str,
        extra_vars: &HashMap<String, String>,
    ) -> Result<Vec<String>, String>;
}

/// 注册表：全部已注册 backend。
pub struct BackendRegistry {
    backends: Vec<Box<dyn EmulatorBackend>>,
}

impl BackendRegistry {
    /// 默认注册集（新增集成在此追加）。
    pub fn with_defaults() -> Self {
        let mut reg = Self {
            backends: Vec::new(),
        };
        reg.register(Box::new(crate::emulator::retroarch::RetroArchBackend));
        reg.register(Box::new(crate::emulator::standalone::StandaloneBackend));
        reg
    }

    pub fn register(&mut self, b: Box<dyn EmulatorBackend>) {
        self.backends.push(b);
    }

    pub fn get(&self, id: &str) -> Option<&dyn EmulatorBackend> {
        self.backends.iter().find(|b| b.id() == id).map(|b| &**b)
    }

    pub fn all(&self) -> &[Box<dyn EmulatorBackend>] {
        &self.backends
    }

    /// 聚合所有 backend 的自动发现。
    pub fn discover_all(&self) -> Vec<BackendSuggestion> {
        let mut out: Vec<BackendSuggestion> = Vec::new();
        for b in &self.backends {
            out.extend(b.detect());
        }
        out
    }

    /// 按 launch_mode 组装启动 argv；未知 mode 回退 standalone 语义。
    pub fn build_launch(
        &self,
        launch_mode: &str,
        executable_path: &str,
        args_template: &str,
        system: &str,
        rom: &str,
        extra_vars: &HashMap<String, String>,
    ) -> Result<Vec<String>, String> {
        let backend = self
            .get(launch_mode)
            .unwrap_or(&crate::emulator::standalone::StandaloneBackend as &dyn EmulatorBackend);
        if !Path::new(executable_path).exists() {
            return Err(format!("可执行文件不存在：{executable_path}"));
        }
        backend.build_launch(executable_path, args_template, system, rom, extra_vars)
    }
}

/// 便捷封装：registry + 展开模板 + 启动请求。
pub fn make_launch_request(
    registry: &BackendRegistry,
    launch_mode: &str,
    executable_path: &str,
    args_template: &str,
    system: &str,
    rom: &str,
    extra_vars: &HashMap<String, String>,
) -> Result<LaunchRequest, String> {
    let argv = registry.build_launch(
        launch_mode,
        executable_path,
        args_template,
        system,
        rom,
        extra_vars,
    )?;
    Ok(LaunchRequest {
        program: String::from(executable_path),
        args: argv,
        workdir: None,
    })
}

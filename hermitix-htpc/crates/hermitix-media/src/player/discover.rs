// media player mpv discovery (rule-22 split)
#[allow(unused_imports)]
use crate::client::{MediaClient, MediaError};
#[allow(unused_imports)]
use serde::{Deserialize, Serialize};
#[allow(unused_imports)]
use std::path::{Path, PathBuf};
#[allow(unused_imports)]
use std::process::Stdio;
#[allow(unused_imports)]
use std::sync::{Arc, Mutex};
#[allow(unused_imports)]
use std::time::Duration;
#[allow(unused_imports)]
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
#[allow(unused_imports)]
use tokio::process::{Child, ChildStdin, Command};
#[allow(unused_imports)]
use tokio::task::JoinHandle;

/// mpv 可执行环境变量（设计口径；兼容旧仓 HERMIT_MPV 拼写）。
pub const MPV_ENV_VAR: &str = "HERMITIX_MPV";
pub const MPV_ENV_VAR_LEGACY: &str = "HERMIT_MPV";
/// 优雅退出宽限：quit 命令后等 mpv 自行退出（音频设备正常释放=无爆音，05 §4.1），
/// 超时才 kill 兜底。
pub const MPV_QUIT_GRACE: Duration = Duration::from_millis(2000);

// ---------- mpv 可执行解析（候选链纯函数；旧仓口径平移） ----------

/// mpv 可执行名（平台差异：Windows 需 .exe 后缀）。
pub fn mpv_exe_names() -> Vec<String> {
    if cfg!(windows) {
        vec![
            "mpv.exe".to_string(),
            "mpv.com".to_string(),
            "mpv.bat".to_string(),
        ]
    } else {
        vec!["mpv".to_string()]
    }
}

/// 常见安装位置（旧仓 player.rs 候选链：winget/scoop 安装**不写 PATH**，
/// 只按 PATH 查找会误报「未安装」，2026-11-17 旧仓实测口径）。
/// 四个入参均取环境变量原始值（None=缺失即跳过该组）。
pub fn common_candidates(
    program_files: Option<&str>,
    program_files_x86: Option<&str>,
    local_appdata: Option<&str>,
    userprofile: Option<&str>,
) -> Vec<PathBuf> {
    let mut v = Vec::new();
    if let Some(pf) = program_files.filter(|s| !s.is_empty()) {
        // winget: shinchiro.mpv
        v.push(PathBuf::from(pf).join("MPV Player").join("mpv.exe"));
        v.push(PathBuf::from(pf).join("mpv").join("mpv.exe"));
    }
    if let Some(pf86) = program_files_x86.filter(|s| !s.is_empty()) {
        v.push(PathBuf::from(pf86).join("mpv").join("mpv.exe"));
    }
    if let Some(local) = local_appdata.filter(|s| !s.is_empty()) {
        v.push(
            PathBuf::from(local)
                .join("Programs")
                .join("mpv")
                .join("mpv.exe"),
        );
        v.push(
            PathBuf::from(local)
                .join("Microsoft")
                .join("WinGet")
                .join("Links")
                .join("mpv.exe"),
        );
    }
    if let Some(home) = userprofile.filter(|s| !s.is_empty()) {
        v.push(
            PathBuf::from(home)
                .join("scoop")
                .join("apps")
                .join("mpv")
                .join("current")
                .join("mpv.exe"),
        );
    }
    v
}

/// PATH 分隔符（Windows `;`，其余 `:`；std::env::split_paths 的纯字符串等价）。
fn path_dirs(path_env: &str) -> Vec<PathBuf> {
    let sep = if cfg!(windows) { ';' } else { ':' };
    path_env
        .split(sep)
        .map(PathBuf::from)
        .filter(|p| !p.as_os_str().is_empty())
        .collect()
}

/// PATH 顺序查找（按目录顺序逐个试 exe 名）。
pub fn find_in_path(
    path_env: Option<&str>,
    exe_names: &[String],
    exists: impl Fn(&Path) -> bool,
) -> Option<PathBuf> {
    let path_env = path_env?;
    for dir in path_dirs(path_env) {
        for name in exe_names {
            let candidate = dir.join(name);
            if exists(&candidate) {
                return Some(candidate);
            }
        }
    }
    None
}

/// 候选链解析（纯函数）：env 覆盖 > 常见安装目录 > PATH；前者命中即返回。
/// env 覆盖不验存在（旧仓口径：显式指定即信任，交由 spawn 报错）。
pub fn resolve_mpv_chain(
    env_override: Option<&str>,
    common: &[PathBuf],
    path_env: Option<&str>,
    exe_names: &[String],
    exists: impl Fn(&Path) -> bool,
) -> Option<PathBuf> {
    if let Some(p) = env_override.map(str::trim).filter(|s| !s.is_empty()) {
        return Some(PathBuf::from(p));
    }
    for c in common {
        if exists(c) {
            return Some(c.clone());
        }
    }
    find_in_path(path_env, exe_names, exists)
}

/// 生产解析：读真实环境变量装配候选链（无命中返回 None，由上层报「未安装」）。
pub fn resolve_mpv_path() -> Option<PathBuf> {
    let env_override = std::env::var_os(MPV_ENV_VAR)
        .or_else(|| std::env::var_os(MPV_ENV_VAR_LEGACY))
        .map(|v| v.to_string_lossy().into_owned());
    let pf = std::env::var_os("ProgramFiles").map(|v| v.to_string_lossy().into_owned());
    let pf86 = std::env::var_os("ProgramFiles(x86)").map(|v| v.to_string_lossy().into_owned());
    let local = std::env::var_os("LOCALAPPDATA").map(|v| v.to_string_lossy().into_owned());
    let home = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(|v| v.to_string_lossy().into_owned());
    let path_env = std::env::var_os("PATH").map(|v| v.to_string_lossy().into_owned());
    resolve_mpv_chain(
        env_override.as_deref(),
        &common_candidates(
            pf.as_deref(),
            pf86.as_deref(),
            local.as_deref(),
            home.as_deref(),
        ),
        path_env.as_deref(),
        &mpv_exe_names(),
        |p| p.is_file(),
    )
}

// ---------- play 链路（04 §4.1 MEDIA-26） ----------

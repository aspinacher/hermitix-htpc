//! 工作区发现与成员模型构造。
//!
//! 职责边界：本模块是唯一碰文件系统的地方；断言逻辑全部在 `model` 里做纯函数求值。

use std::path::{Path, PathBuf};

use crate::manifest::{parse_manifest, Dep};
use crate::model::{Kind, Member, UI_SCAN_MEMBERS};

/// 本地开发默认工具链：rust-toolchain.toml 钉 stable 通道与 clippy/rustfmt 组件、但**刻意不钉
/// host triple**（避免破坏 ubuntu headless CI job，见 rust-toolchain.toml 头注），故 xtask 对派生
/// 的 cargo/rustc 进程显式 override 到 msvc 宿主持，持久固化本机门禁环境。调用方显式设置的
/// RUSTUP_TOOLCHAIN 优先（`toolchain_in_effect` 与 run_cargo/run_capture/doctor 三处派生均先判
/// env 再落默认）；doctor 实测生效值即本常量。
pub const DEFAULT_TOOLCHAIN: &str = "stable-x86_64-pc-windows-msvc";

/// 解析工作区根：优先 `CARGO_MANIFEST_DIR` 的父目录，回退当前 exe 路径上溯。
pub fn workspace_root() -> PathBuf {
    if let Some(dir) = std::env::var_os("CARGO_MANIFEST_DIR") {
        let manifest_dir = PathBuf::from(dir);
        if let Some(parent) = manifest_dir.parent() {
            if parent.join("Cargo.toml").is_file() {
                return parent.to_path_buf();
            }
        }
    }
    let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("."));
    let mut cur = exe
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));
    loop {
        if cur.join("Cargo.toml").is_file()
            && cur.join("crates").is_dir()
            && cur.join("app").is_dir()
        {
            return cur;
        }
        if !cur.pop() {
            break;
        }
    }
    cur
}

/// 发现的成员目录：(成员目录, Cargo.toml)。规则：`crates/*` + `app`。
fn member_dirs(root: &Path) -> Vec<(PathBuf, PathBuf)> {
    let mut out: Vec<(PathBuf, PathBuf)> = Vec::new();
    if let Ok(entries) = std::fs::read_dir(root.join("crates")) {
        for e in entries.flatten() {
            let dir = e.path();
            if !dir.is_dir() {
                continue;
            }
            let manifest = dir.join("Cargo.toml");
            if manifest.is_file() {
                out.push((dir, manifest));
            }
        }
    }
    let app = root.join("app");
    if app.join("Cargo.toml").is_file() {
        out.push((app.clone(), app.join("Cargo.toml")));
    }
    out
}

/// 入口源文件行数：优先 src/main.rs，其次 src/lib.rs，都没有记 0。
fn count_entry_lines(dir: &Path) -> usize {
    for f in ["src/main.rs", "src/lib.rs"] {
        if let Ok(text) = std::fs::read_to_string(dir.join(f)) {
            return text.lines().count();
        }
    }
    0
}

/// 递归扫描 src 下 .rs 源码中的禁用 UI 导入（按行首 `use gtk` / `use gtk4` / `use libadwaita` 判定）。
fn scan_ui_imports(base: &Path, dir: &Path, hits: &mut Vec<String>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut items: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    items.sort();
    for p in items {
        if p.is_dir() {
            scan_ui_imports(base, &p, hits);
            continue;
        }
        if p.extension().and_then(|e| e.to_str()) != Some("rs") {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&p) else {
            continue;
        };
        for (i, line) in text.lines().enumerate() {
            let t = line.trim_start();
            if t.starts_with("use gtk")
                || t.starts_with("use gtk4")
                || t.starts_with("use libadwaita")
            {
                let rel = p
                    .strip_prefix(base)
                    .map(|r| r.display().to_string())
                    .unwrap_or_else(|_| p.display().to_string());
                hits.push(format!("{}:{}: {}", rel, i + 1, t.trim_end()));
            }
        }
    }
}

/// 行是否命中 OS 临时目录调用：注释行（trim 后以 `//` 开头）整行不判——规范注记
/// 复述禁用语样与被注释掉的代码都不产生真实调用；代码行（含尾随注释）才判定含
/// `env::temp_dir()` 调用或裸 `tempfile::tempdir()`（政策目录形态
/// `tempfile::tempdir_in(` 放行）。
fn line_flags_temp_call(line: &str) -> bool {
    let t = line.trim();
    if t.starts_with("//") {
        return false;
    }
    let bare_tempdir = t.contains("tempfile::tempdir(") && !t.contains("tempfile::tempdir_in(");
    t.contains("env::temp_dir()") || bare_tempdir
}

/// R8：递归扫描 src/tests 下 .rs 源码中的 OS 临时目录调用（2026-11-29 硬规则）。
/// 判定见 `line_flags_temp_call`。hermitix-core/src/tmp.rs 为政策模块自身（doc 需
/// 复述禁用语样）——白名单按**成员名**收紧：其他成员若建同名文件，其真实调用仍须
/// 红（按路径一律白名单会开 R8 侧门）。
fn scan_os_temp_hits(member: &str, base: &Path, dir: &Path, hits: &mut Vec<String>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut items: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    items.sort();
    for p in items {
        if p.is_dir() {
            scan_os_temp_hits(member, base, &p, hits);
            continue;
        }
        if p.extension().and_then(|e| e.to_str()) != Some("rs") {
            continue;
        }
        // 白名单：仅 hermitix-core 政策模块自身（doc 复述禁用语样，非调用）
        let rel = p
            .strip_prefix(base)
            .map(|r| r.display().to_string().replace('\\', "/"))
            .unwrap_or_default();
        if member == "hermitix-core" && rel == "src/tmp.rs" {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&p) else {
            continue;
        };
        for (i, line) in text.lines().enumerate() {
            if line_flags_temp_call(line) {
                let rel = p
                    .strip_prefix(base)
                    .map(|r| r.display().to_string())
                    .unwrap_or_else(|_| p.display().to_string());
                hits.push(format!("{}:{}: {}", rel, i + 1, line.trim_end()));
            }
        }
    }
}

/// 构造成员模型（纯数据；读文件失败或成员无法分类一律报错，fail-closed）。
pub fn build_model(root: &Path) -> Result<Vec<Member>, String> {
    let mut members: Vec<Member> = Vec::new();
    for (dir, manifest) in member_dirs(root) {
        let text = std::fs::read_to_string(&manifest)
            .map_err(|e| format!("读取 {} 失败：{}", manifest.display(), e))?;
        let view = parse_manifest(&text);
        let name = view
            .package_name
            .clone()
            .ok_or_else(|| format!("{} 未解析到 [package] name", manifest.display()))?;
        let kind = Kind::from_member_name(&name)
            .ok_or_else(|| format!("成员 {} 无法分类（不在 Shared/Domain/App 名单内）", name))?;
        let deps: Vec<Dep> = view.deps.clone();
        let features: Vec<String> = view.features.clone();
        let main_rs_lines = count_entry_lines(&dir);
        let mut ui_import_hits: Vec<String> = Vec::new();
        if UI_SCAN_MEMBERS.contains(&name.as_str()) {
            scan_ui_imports(&dir.join("src"), &dir.join("src"), &mut ui_import_hits);
        }
        let mut os_temp_hits: Vec<String> = Vec::new();
        for sub in ["src", "tests"] {
            scan_os_temp_hits(&name, &dir, &dir.join(sub), &mut os_temp_hits);
        }
        members.push(Member {
            name,
            kind,
            manifest_path: manifest.display().to_string(),
            deps,
            features,
            main_rs_lines,
            ui_import_hits,
            os_temp_hits,
        });
    }
    members.sort_by(|a, b| a.name.cmp(&b.name));
    if members.is_empty() {
        return Err(format!(
            "{} 下未发现任何成员（crates/* 或 app 缺失）",
            root.display()
        ));
    }
    Ok(members)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 真实调用形态命中：std::env::temp_dir() / env::temp_dir() / 裸 tempfile::tempdir()。
    #[test]
    fn line_flags_real_temp_calls() {
        assert!(line_flags_temp_call("let d = std::env::temp_dir()?;"));
        assert!(line_flags_temp_call("    env::temp_dir()"));
        assert!(line_flags_temp_call(
            "let d = tempfile::tempdir().unwrap();"
        ));
    }

    /// 政策目录形态与普通代码行不命中。
    #[test]
    fn line_ignores_policy_dir_and_plain_lines() {
        assert!(!line_flags_temp_call(
            "let d = tempfile::tempdir_in(policy_dir())?;"
        ));
        assert!(!line_flags_temp_call("let d = crate::tmp::scratch_dir();"));
        assert!(!line_flags_temp_call("fn policy_root() -> PathBuf {"));
    }

    /// 规范注记（行首注释复述禁用语样）不命中——与 scanner 元文档豁免同族的防假红。
    #[test]
    fn line_ignores_doc_mentions_of_banned_calls() {
        assert!(!line_flags_temp_call(
            "// 禁 env::temp_dir()，一律走 hermitix-core::tmp"
        ));
        assert!(!line_flags_temp_call(
            "//! R8：禁裸 tempfile::tempdir()（2026-11-29 硬规则）"
        ));
        assert!(!line_flags_temp_call(
            "/// 反例：env::temp_dir() 直接调用会被 R8 抓"
        ));
    }
}

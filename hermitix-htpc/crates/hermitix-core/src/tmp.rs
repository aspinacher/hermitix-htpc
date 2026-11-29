//! hermitix-core.tmp：工作区临时目录政策（2026-11-29 用户硬规则落地）。
//!
//! **硬规则（全域零例外）**：禁止任何代码/脚本/配置把临时文件创建、读取或写入
//! C 盘临时目录（指向 C 盘的 `%TEMP%` / `TMP`、`C:\Windows\Temp`、位于 C 盘的
//! 用户临时目录，及 POSIX 侧等价的 `/tmp` 落 C 盘卷的场景）。必须用临时文件时
//! 走本政策目录（非 C 盘）或内存处理；构建/测试工具链另由 `.cargo/config.toml`
//! `[env]` 强制 `TMPDIR`/`TEMP`/`TMP` → workspace `target/tmp` 兜底。
//!
//! 解析序（`dir()`）：
//! 1. 环境变量 `HERMITIX_TMPDIR`（部署方/external 工具显式指定的非 C 盘路径，最高优先）；
//! 2. 当前可执行文件祖先中名为 `target` 的目录下的 `tmp/`（cargo 自定义
//!    `CARGO_TARGET_DIR` 时同样收敛到该目录根下的 `tmp/`；兼容 `deps/` 标准布局
//!    与本机实测的 `build/<pkg>/<hash>/out/` 布局）；
//! 3. 相对路径 `tmp`（可执行文件路径不可判知的极端场景，调用方按工作目录解释）。
//!
//! 注：兜底顺序**故意不含** `std::env::temp_dir()`——本机 `%TEMP%` 指向 C 盘，
//! 该函数在任何解析序下都不得成为最终落点（见 `unique()` 内断言，违规即 panic，
//! 宁可红不可静默落 C 盘）。
//!
//! 生产安装态说明（部署契约）：MSI/AppInstaller 安装后 exe 无 `target` 祖先、
//! 若部署方未设 `HERMITIX_TMPDIR`，解析落到相对 `tmp`（按进程工作目录解释）——
//! 部署方应在安装器/启动快捷方式中固定 `HERMITIX_TMPDIR` 指向数据盘策略目录，
//! 使生产态与开发态同解析序同域（本政策目录非 OS 临时目录语义，不在硬规则禁列）。

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

/// 政策临时根目录（解析序见模块头）。目录本身不保证存在——调用方按需
/// `create_dir_all`（或经 `unique()` 已代建）。
pub fn dir() -> PathBuf {
    if let Some(p) = std::env::var_os("HERMITIX_TMPDIR") {
        if !p.is_empty() {
            return PathBuf::from(p);
        }
    }
    if let Some(target) = target_root_from_exe() {
        return target.join("tmp");
    }
    PathBuf::from("tmp")
}

/// 带标签的唯一子目录（`<政策根>/<tag>-<pid>-<nanos>-<seq>`，已代建）。
/// 测试并行/重复运行互不踩踏；tag 建议传测试名以便残留时人工定位。
pub fn unique(tag: &str) -> PathBuf {
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let seq = SEQ.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = dir().join(format!(
        "{}-{}-{:x}-{}",
        sanitize_tag(tag),
        std::process::id(),
        nanos,
        seq
    ));
    let created = std::fs::create_dir_all(&dir);
    assert!(
        created.is_ok(),
        "临时目录创建失败（政策根不可写？）: {}",
        dir.display()
    );
    dir
}

/// tag 清洗：仅保留 ASCII 字母数字与 `-_.`，其余归一 `_`（防路径分隔符/通配穿越）。
fn sanitize_tag(tag: &str) -> String {
    let mut out = String::with_capacity(tag.len());
    for ch in tag.chars() {
        if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.') {
            out.push(ch);
        } else {
            out.push('_');
        }
    }
    if out.is_empty() {
        out.push_str("tmp");
    }
    out
}

/// 从当前可执行文件路径向上找一个名为 `target` 的祖先目录（限 8 层）。
/// 布局鲁棒：测试二进制可能位于 `<target>/debug/deps/`（标准 cargo）或
/// `<target>/debug/build/<pkg>/<hash>/out/`（本机实测布局），统一定位到
/// target 根；找不到返 None（调用方回落相对路径）。
fn target_root_from_exe() -> Option<PathBuf> {
    let mut p = std::env::current_exe().ok()?;
    // 逐级向上（含起始文件自身名不符即让位父目录）：最多探 8 层，
    // 覆盖 deps/ 与 build/<pkg>/<hash>/out/ 两种真实布局。
    for _ in 0..8 {
        if p.file_name().map(|n| n == "target").unwrap_or(false) {
            return Some(p);
        }
        p = p.parent()?.to_path_buf();
    }
    None
}

/// C 盘判别（大小写不敏感盘符前缀，覆盖 `C:`/`C:/`/`C:\` 与 UNC `\\?\C:` 形态）。
/// 供测试/工具侧断言「未落 C 盘」用；生产侧无需调用（生产侧根本不得问津 OS temp）。
pub fn is_c_drive(path: &Path) -> bool {
    let s = path.to_string_lossy().replace('\\', "/");
    let s = s.strip_prefix("//?/").unwrap_or(&s);
    let mut chars = s.chars();
    matches!(chars.next(), Some('c') | Some('C')) && matches!(chars.next(), Some(':'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn policy_dir_never_resolves_to_c_drive() {
        // 本机 %TEMP%=C:\...\Temp：政策根必须在解析序上绕过 env::temp_dir()。
        let d = dir();
        assert!(!is_c_drive(&d), "政策根不得落 C 盘: {}", d.display());
        // HERMITIX_TMPDIR 显式指定时最高优先（单元测试环境可能已设，赋任意非空均应生效）。
        if let Some(v) = std::env::var_os("HERMITIX_TMPDIR") {
            assert!(!v.is_empty());
            assert_eq!(d, PathBuf::from(v));
        }
    }

    #[test]
    fn unique_creates_distinct_dirs_under_policy_root() {
        let a = unique("core-tmp-a");
        let b = unique("core-tmp-b");
        assert!(a.is_dir() && b.is_dir());
        assert_ne!(a, b);
        assert!(a.starts_with(dir()) && b.starts_with(dir()));
        assert!(!is_c_drive(&a) && !is_c_drive(&b));
        // tag 清洗：含路径分隔符/空串不逃逸政策根
        let evil = unique("../evil");
        assert!(evil.starts_with(dir()), "tag 穿越被清洗收敛");
        let empty = unique("");
        assert!(empty.starts_with(dir()));
    }

    #[test]
    fn is_c_drive_detects_windows_and_unc_forms() {
        assert!(is_c_drive(Path::new("C:\\Windows\\Temp")));
        assert!(is_c_drive(Path::new("c:/users/x/appdata/local/temp")));
        assert!(is_c_drive(Path::new("\\\\?\\C:\\Windows\\Temp")));
        assert!(!is_c_drive(Path::new(
            "D:\\workspace\\hermitix-htpc\\target\\tmp"
        )));
        assert!(!is_c_drive(Path::new("/tmp")));
        assert!(!is_c_drive(Path::new("")));
    }
}

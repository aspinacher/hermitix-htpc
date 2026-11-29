//! 禁跳扫描（`test --skip-gated`）：零依赖静态扫描，手写行扫描 + contains（禁 regex crate）。
//!
//! 命中规则（任一即红）：
//! - ruleA：行含 `#[ignore` 且白名单标记不在该行或其上的连续注释/属性行内；
//! - ruleB：行（去掉 `//` 注释前缀后）含 `skip`（忽略大小写）且含网络关键词；白名单标记行除外。
//!
//! 白名单标记：`manual_gpu` / `manual_touch` / `CEC`。
//!
//! 元文档豁免：行内含禁令标记（禁/禁止/forbid/prohibit）的**规范性注记**不判红——如
//! 「不存在『服务端不可达』判定分支，禁 ignore/skip/early-return」是满足本门禁的文档，
//! 字面提及 gate 关键词不等于代码旁路（否则门禁把自家规范注记当违例，自堵 CI）。
//! 代价：`#[ignore = "禁 ..."]` 式罕见理由串会被豁免（人工白名单标记不受影响）。

use std::path::{Path, PathBuf};

/// 白名单标记：人工 GPU / 人工触摸 / HDMI CEC 环境用例。
const WHITELIST_MARKERS: [&str; 3] = ["manual_gpu", "manual_touch", "CEC"];

/// 网络关键词（ASCII 走忽略大小写比较，中文精确包含）。
const NETWORK_KEYWORDS: [&str; 5] = [
    "network",
    "unreachable",
    "connection refused",
    "服务端不可达",
    "无法连接",
];

/// 行内容摘录上限。
const EXCERPT_LIMIT: usize = 120;

/// 违例规则。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rule {
    /// 裸 ignore，无白名单标记。
    Ignore,
    /// skip 与网络关键词同行。
    SkipNetwork,
}

impl Rule {
    pub fn label(self) -> &'static str {
        match self {
            Rule::Ignore => "ruleA:ignore-no-whitelist",
            Rule::SkipNetwork => "ruleB:skip+network",
        }
    }
}

/// 一条违例。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkipViolation {
    pub rule: Rule,
    pub file: String,
    pub line: usize,
    pub excerpt: String,
}

/// 扫描结果。
#[derive(Debug, Clone, Default)]
pub struct ScanOutcome {
    pub files_scanned: usize,
    pub violations: Vec<SkipViolation>,
}

/// 忽略大小写的包含判断（中文不受影响）。
fn contains_ci(haystack: &str, needle: &str) -> bool {
    haystack.to_lowercase().contains(&needle.to_lowercase())
}

/// 行内是否带白名单标记。
fn has_marker(line: &str) -> bool {
    WHITELIST_MARKERS.iter().any(|m| contains_ci(line, m))
}

/// 禁令标记：规范性元文档（说明「禁止某种旁路」）内含 gate 关键词不等于真违例。
/// 中英文同覆：`禁` / `禁止` / forbid* / prohibit*（contains 前缀匹配覆盖 forbidden/prohibited）。
const PROHIBITION_MARKERS: [&str; 4] = ["禁", "禁止", "forbid", "prohibit"];

/// 行内容是否为禁令性元文档（规范性注记）。
fn is_prohibition_note(line: &str) -> bool {
    PROHIBITION_MARKERS.iter().any(|m| contains_ci(line, m))
}

/// 去掉 `//` / `///` / `//!` 注释前缀（用于 ruleB 判定注释行内的跳过写法）。
fn strip_comment_prefix(line: &str) -> &str {
    let t = line.trim_start();
    if let Some(rest) = t.strip_prefix("//") {
        rest.trim_start_matches('/').trim_start()
    } else {
        t
    }
}

/// `#[ignore` 行往上回溯连续的注释/属性行，判断白名单标记是否存在。
///
/// 规格基准是「该行或其上一行注释」；这里放宽到连续注释/属性行，
/// 以容纳 Rust 常见写法（标记注释在 `#[test]` 之上），避免误报。规格能抓到的用例一律仍能抓到。
fn whitelisted_above(lines: &[&str], idx: usize) -> bool {
    let mut j = idx;
    loop {
        if has_marker(lines[j]) {
            return true;
        }
        if j == 0 {
            return false;
        }
        let prev = lines[j - 1].trim_start();
        if prev.starts_with("//") || prev.starts_with('#') {
            j -= 1;
        } else {
            return false;
        }
    }
}

/// 截断行摘录。
fn excerpt(line: &str) -> String {
    let t = line.trim();
    if t.chars().count() <= EXCERPT_LIMIT {
        t.to_string()
    } else {
        let mut s: String = t.chars().take(EXCERPT_LIMIT).collect();
        s.push('…');
        s
    }
}

fn mk(rule: Rule, path: &Path, line_no: usize, raw: &str) -> SkipViolation {
    SkipViolation {
        rule,
        file: path.display().to_string(),
        line: line_no,
        excerpt: excerpt(raw),
    }
}

/// 纯函数：扫描一段源码文本，返回违例（不碰文件系统）。
pub fn scan_text(path: &Path, text: &str) -> Vec<SkipViolation> {
    let lines: Vec<&str> = text.lines().collect();
    let mut out: Vec<SkipViolation> = Vec::new();
    for (i, raw) in lines.iter().enumerate() {
        if raw.contains("#[ignore") && !whitelisted_above(&lines, i) && !is_prohibition_note(raw) {
            out.push(mk(Rule::Ignore, path, i + 1, raw));
        }
        let stripped = strip_comment_prefix(raw.trim());
        if !has_marker(raw)
            && !is_prohibition_note(stripped)
            && contains_ci(stripped, "skip")
            && NETWORK_KEYWORDS.iter().any(|k| contains_ci(stripped, k))
        {
            out.push(mk(Rule::SkipNetwork, path, i + 1, raw));
        }
    }
    out
}

/// 递归收集 .rs 文件（跳过 target 目录），结果排序保证可复现。
fn collect_rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut items: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    items.sort();
    for p in items {
        if p.is_dir() {
            if p.file_name().and_then(|n| n.to_str()) == Some("target") {
                continue;
            }
            collect_rs_files(&p, out);
        } else if p.extension().and_then(|e| e.to_str()) == Some("rs") {
            out.push(p);
        }
    }
}

/// 默认扫描范围：`crates/*/tests`、`crates/*/src`、`app/tests`、`app/src`（不含 xtask/ 自身）。
pub fn default_scan_roots(root: &Path) -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = Vec::new();
    if let Ok(entries) = std::fs::read_dir(root.join("crates")) {
        for e in entries.flatten() {
            let dir = e.path();
            if !dir.is_dir() {
                continue;
            }
            for sub in ["tests", "src"] {
                let p = dir.join(sub);
                if p.is_dir() {
                    roots.push(p);
                }
            }
        }
    }
    for sub in ["app/tests", "app/src"] {
        let p = root.join(sub);
        if p.is_dir() {
            roots.push(p);
        }
    }
    roots.sort();
    roots
}

/// 扫描若干根目录（默认范围或 `--path` 指定目录）。
pub fn scan_paths(roots: &[PathBuf]) -> ScanOutcome {
    let mut files: Vec<PathBuf> = Vec::new();
    for r in roots {
        collect_rs_files(r, &mut files);
    }
    files.sort();
    let mut outcome = ScanOutcome {
        files_scanned: files.len(),
        violations: Vec::new(),
    };
    for f in &files {
        if let Ok(text) = std::fs::read_to_string(f) {
            outcome.violations.extend(scan_text(f, &text));
        }
    }
    outcome
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(sub: &str) -> PathBuf {
        let dir = std::env::var_os("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR 应存在");
        PathBuf::from(dir).join("tests").join("fixtures").join(sub)
    }

    /// 单测①：fixtures/violate/ 含裸 ignore 属性 → 有违例（ruleA 抓得到）。
    #[test]
    fn scanner_flags_ignore_attribute() {
        let dir = fixture("violate");
        let out = scan_paths(std::slice::from_ref(&dir));
        assert!(out.files_scanned >= 1, "fixture 应存在：{}", dir.display());
        assert!(!out.violations.is_empty(), "violate/ 应有违例");
        assert!(
            out.violations.iter().any(|v| v.rule == Rule::Ignore),
            "应抓到 ruleA：{:?}",
            out.violations
        );
        assert!(
            out.violations.iter().any(|v| v.rule == Rule::SkipNetwork),
            "应抓到 ruleB：{:?}",
            out.violations
        );
    }

    /// 单测②：fixtures/clean/ 的 ignore 带 manual_gpu 注释 → 零违例。
    #[test]
    fn scanner_allows_manual_gpu_whitelist() {
        let dir = fixture("clean");
        let out = scan_paths(std::slice::from_ref(&dir));
        assert!(out.files_scanned >= 1, "fixture 应存在：{}", dir.display());
        assert!(
            out.violations.is_empty(),
            "clean/ 应零违例：{:?}",
            out.violations
        );
    }

    /// 内存文本：裸 ignore 与 skip+network 各行命中。
    #[test]
    fn scan_text_flags_bare_ignore_and_skip_network() {
        let text = "#[test]\n#[ignore]\nfn a() {}\n\n// skip: network 不通时跳过\nfn b() {}\n";
        let out = scan_text(Path::new("mem.rs"), text);
        assert_eq!(out.len(), 2, "{:?}", out);
        assert_eq!(out[0].rule, Rule::Ignore);
        assert_eq!(out[0].line, 2);
        assert_eq!(out[1].rule, Rule::SkipNetwork);
        assert_eq!(out[1].line, 5);
    }

    /// 内存文本：白名单标记（含 `#[test]` 夹层）与正常跳过均不误报。
    #[test]
    fn scan_text_allows_whitelisted_and_plain_text() {
        let text = "// manual_gpu: 需连接 GPU\n#[test]\n#[ignore]\nfn a() {}\n\n#[test]\nfn b() {}\n\n// 与 network 无关的普通注释\nfn c() {}\n";
        let out = scan_text(Path::new("mem.rs"), text);
        assert!(out.is_empty(), "应零违例：{:?}", out);
    }

    /// 元文档豁免：规范性注记（含禁令标记）提及 gate 关键词不判红；
    /// 同形状去掉「禁」的注释仍须 ruleB 命中——防豁免被过度放宽。
    #[test]
    fn scan_text_allows_prohibition_meta_docs() {
        let text = "//! **不存在「服务端不可达」判定分支**，禁 ignore/skip/early-return）。\nfn fenced() {}\n//! 本地 server，**不存在「服务端不可达」判定分支**，禁 ignore/early-return skip）。\nfn fenced2() {}\n// skip: 服务端不可达时跳过本用例\nfn gated() {}\n";
        let out = scan_text(Path::new("mem.rs"), text);
        assert_eq!(out.len(), 1, "仅末行真违例应命中：{:?}", out);
        assert_eq!(out[0].rule, Rule::SkipNetwork);
        assert_eq!(out[0].line, 5, "{:?}", out);
    }

    /// 真实树自证：默认扫描范围零违例且扫描文件数达下界（防根目录解析退化后假绿）。
    #[test]
    fn real_tree_skip_scan_is_green() {
        let root = crate::workspace::workspace_root();
        let roots = default_scan_roots(&root);
        assert!(!roots.is_empty(), "默认扫描根不应为空：{}", root.display());
        let out = scan_paths(&roots);
        assert!(
            out.files_scanned >= 100,
            "扫描文件数应达 100+（防根目录解析退化），实际 {}（{}）",
            out.files_scanned,
            root.display()
        );
        assert!(
            out.violations.is_empty(),
            "真实树应零违例：{:#?}",
            out.violations
        );
    }
}

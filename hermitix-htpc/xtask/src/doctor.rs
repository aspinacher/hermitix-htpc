//! doctor 的测试编译状态归类（纯函数，可单测）。
//!
//! `cargo xtask doctor` 会在宿主 workspace 跑一次 `cargo test --workspace --no-run`：
//! 编译干净时 doctor 输出与既有版本完全一致；编译失败时归类为「测试代码编译失败」，
//! 输出失败 test target 名 + 前 3 条诊断行 + 一句行动提示。

/// 行动提示（dev-dependencies 新增未同步 Cargo.lock 是当前最高频原因）。
pub const COMPILE_FAILURE_HINT: &str =
    "行动提示：若本次只是新增/调整依赖（例如 app→net→xtask 的 dev-dependencies），先跑一次 cargo check 同步 Cargo.lock；按上面的 test target 名定位是哪批用例编译不过。";

/// 一次测试编译失败的归类结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TestCompileFailure {
    /// 失败的 test target（如 `hermitix-net (test "s15_gate")`）。
    pub targets: Vec<String>,
    /// 前若干条诊断行（已 trim）。
    pub diagnostics: Vec<String>,
    /// 行动提示。
    pub hint: &'static str,
}

/// 从 `could not compile \`name\` (test "x")` 行提取 target 标识。
fn extract_target(line: &str) -> Option<String> {
    let start = line.find('`')?;
    let rest = &line[start + 1..];
    let end = rest.find('`')?;
    let name = &rest[..end];
    let tail = &rest[end + 1..];
    let paren = tail
        .find('(')
        .and_then(|i| tail[i..].find(')').map(|j| tail[i..i + j + 1].to_string()));
    match paren {
        Some(p) if p.contains("test") => Some(format!("{} {}", name, p)),
        _ => Some(name.to_string()),
    }
}

/// 归类 `cargo test --workspace --no-run` 输出；没有编译错误返回 None（视为干净）。
pub fn classify_compile_failure(output: &str) -> Option<TestCompileFailure> {
    let lines: Vec<&str> = output.lines().collect();
    let has_error = lines.iter().any(|l| {
        let t = l.trim();
        t.starts_with("error")
            || t.contains("could not compile")
            || t.contains("process didn't exit successfully")
    });
    if !has_error {
        return None;
    }

    let mut targets: Vec<String> = Vec::new();
    for line in &lines {
        let t = line.trim();
        if t.contains("could not compile") {
            if let Some(name) = extract_target(t) {
                if !targets.contains(&name) {
                    targets.push(name);
                }
            }
        }
    }

    let mut diagnostics: Vec<String> = Vec::new();
    for line in &lines {
        let t = line.trim();
        if t.is_empty()
            || t.contains("could not compile")
            || t.contains("process didn't exit successfully")
        {
            continue;
        }
        if t.starts_with("error")
            || t.starts_with("-->")
            || t.starts_with("help:")
            || t.starts_with("warning:")
        {
            diagnostics.push(t.to_string());
        }
        if diagnostics.len() == 3 {
            break;
        }
    }

    Some(TestCompileFailure {
        targets,
        diagnostics,
        hint: COMPILE_FAILURE_HINT,
    })
}

/// 渲染 hint（含 `test target` 字样，供 doctor 直接打印）。
pub fn render_test_compile_failure(f: &TestCompileFailure) -> String {
    let mut lines: Vec<String> = Vec::new();
    if f.targets.is_empty() {
        lines.push("[FAIL] 测试代码编译失败：未能解析出 test target 名".to_string());
    } else {
        lines.push(format!(
            "[FAIL] 测试代码编译失败：test target {}",
            f.targets.join(", ")
        ));
    }
    for d in &f.diagnostics {
        lines.push(format!("       > {}", d));
    }
    lines.push(format!("       {}", f.hint));
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 单测：合成编译失败输出 → hint 含 "test target" 字样与 target 名、行动提示。
    #[test]
    fn render_hint_mentions_test_target_for_synthetic_failure() {
        let out = "error[E0433]: use of unresolved module or crate `serde_json`\n  --> crates/hermitix-net/tests/s15_gate.rs:2:5\n   = note: something\nerror: could not compile `hermitix-net` (test \"s15_gate\")\n\nerror: process didn't exit successfully: `rustc --crate-name s15 ...` (exit code: 1)\n";
        let f = classify_compile_failure(out).expect("应归类为编译失败");
        assert_eq!(
            f.targets,
            vec!["hermitix-net (test \"s15_gate\")".to_string()]
        );
        let rendered = render_test_compile_failure(&f);
        assert!(rendered.contains("test target"), "{}", rendered);
        assert!(rendered.contains("hermitix-net"), "{}", rendered);
        assert!(rendered.contains("行动提示"), "{}", rendered);
        assert!(
            rendered.contains("s15_gate.rs:2:5"),
            "应带诊断行：{}",
            rendered
        );
    }

    /// 单测：编译干净 → None（doctor 维持既有输出）。
    #[test]
    fn classify_returns_none_when_compile_clean() {
        let out = "   Compiling hermitix-app v0.1.0 (D://ws//app)/n    Finished `test` profile [unoptimized] target(s) in 0.05s\n";
        assert!(classify_compile_failure(out).is_none());
    }
}

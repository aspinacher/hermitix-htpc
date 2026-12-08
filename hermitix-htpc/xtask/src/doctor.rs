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

/// mpv 探测结果（doctor 只报事实；域层候选链的唯一真相在
/// crates/hermitix-media/src/player/discover.rs，doctor **不复刻**——xtask 零依赖
/// 硬约束见 xtask/Cargo.toml:2-4）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MpvProbe {
    /// `HERMITIX_MPV` 显式覆盖（域层最高优先级，显式指定即信任）。
    Override(std::path::PathBuf),
    /// PATH 中命中。
    InPath(std::path::PathBuf),
    /// PATH 未命中（**必要不充分**：域层还会查 winget/scoop 常见安装路径）。
    NotFound,
}

/// 探测 mpv（只查 env 覆盖 + PATH；禁复刻域层 winget/scoop 候选链）。
pub fn probe_mpv() -> MpvProbe {
    if let Some(path) = std::env::var_os("HERMITIX_MPV") {
        if !path.is_empty() {
            return MpvProbe::Override(std::path::PathBuf::from(path));
        }
    }
    if let Some(path) = which_mpv() {
        return MpvProbe::InPath(path);
    }
    MpvProbe::NotFound
}

/// PATH 中的 mpv 可执行（Windows 需 .exe/.com/.bat 后缀）。
pub fn which_mpv() -> Option<std::path::PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    let names: Vec<String> = if cfg!(windows) {
        vec![
            "mpv.exe".to_string(),
            "mpv.com".to_string(),
            "mpv.bat".to_string(),
        ]
    } else {
        vec!["mpv".to_string()]
    };
    for dir in std::env::split_paths(&path_var) {
        for name in &names {
            let candidate = dir.join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

/// mpv 版本（首行）；失败返回人读原因。
pub fn mpv_version(path: &std::path::Path) -> Result<String, String> {
    let out = std::process::Command::new(path)
        .arg("--version")
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(format!("退出码 {:?}", out.status.code()));
    }
    let first = String::from_utf8_lossy(&out.stdout)
        .lines()
        .next()
        .unwrap_or("")
        .trim()
        .to_string();
    if first.is_empty() {
        return Err("版本输出为空".to_string());
    }
    Ok(first)
}

/// GTK4 开发依赖版本（pkg-config）；失败返回人读原因。
pub fn probe_gtk4_version() -> Result<String, String> {
    let out = std::process::Command::new("pkg-config")
        .arg("--modversion")
        .arg("gtk4")
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    let version = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if version.is_empty() {
        return Err("pkg-config 输出为空".to_string());
    }
    Ok(version)
}

/// doctor 运行时依赖体检的输出行（纯函数，可单测判红口径）。
///
/// 判红口径：仅 **GTK4 开发依赖缺失**判红（构建 hermitix-ui 必需）；
/// mpv 缺失/不可执行均为 WARN（mpv 不打包、winget 引导，见卷O4:12 / 卷O5:67）。
pub fn render_runtime_deps(
    gtk4: Result<String, String>,
    mpv: &MpvProbe,
    mpv_version_result: Option<Result<String, String>>,
) -> (Vec<String>, bool) {
    let mut lines = Vec::new();
    let mut fatal = false;
    match gtk4 {
        Ok(version) => lines.push(format!("[OK] GTK4 开发依赖：{}", version)),
        Err(message) => {
            fatal = true;
            lines.push(format!(
                "[FAIL] GTK4 开发依赖缺失（{}）：构建 hermitix-ui 必需（pkg-config 不可用或 gtk4.pc 缺失）",
                message
            ));
        }
    }
    match mpv {
        MpvProbe::Override(path) => {
            lines.push(format!("[OK] mpv 路径覆盖（HERMITIX_MPV）：{}", path.display()));
        }
        MpvProbe::InPath(path) => {
            lines.push(format!("[OK] mpv 在 PATH：{}", path.display()));
        }
        MpvProbe::NotFound => {
            lines.push(
                "[WARN] mpv 未在 PATH（域层探测还会查 winget/scoop 常见安装路径，故本项为必要不充分条件；播放真机验证需 mpv；安装：winget install shinchiro.mpv）"
                    .to_string(),
            );
            return (lines, fatal);
        }
    }
    if let Some(result) = mpv_version_result {
        match result {
            Ok(version) => lines.push(format!("[OK] mpv 版本：{}", version)),
            Err(message) => lines.push(format!("[WARN] mpv 存在但无法执行（{}）", message)),
        }
    }
    (lines, fatal)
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

    /// 单测：GTK4 可探测 + mpv 在 PATH → 两项 OK、版本行在、**不判红**。
    #[test]
    fn runtime_deps_ok_when_gtk4_present_and_mpv_in_path() {
        let (lines, fatal) = render_runtime_deps(
            Ok("4.24.2".to_string()),
            &MpvProbe::InPath(std::path::PathBuf::from("C:/bin/mpv.exe")),
            Some(Ok("mpv 0.38.0".to_string())),
        );
        assert!(!fatal, "GTK 可探测 + mpv 在 PATH 不应判红");
        let text = lines.join("\n");
        assert!(text.contains("[OK] GTK4 开发依赖：4.24.2"), "{}", text);
        assert!(text.contains("[OK] mpv 在 PATH"), "{}", text);
        assert!(text.contains("[OK] mpv 版本：mpv 0.38.0"), "{}", text);
    }

    /// 单测：GTK4 缺失 → **判红**（构建 hermitix-ui 必需）。
    #[test]
    fn runtime_deps_fatal_when_gtk4_missing() {
        let (lines, fatal) = render_runtime_deps(
            Err("pkg-config 不可用".to_string()),
            &MpvProbe::NotFound,
            None,
        );
        assert!(fatal, "GTK4 缺失必须判红");
        let text = lines.join("\n");
        assert!(text.contains("[FAIL] GTK4 开发依赖缺失"), "{}", text);
        assert!(text.contains("pkg-config 不可用"), "{}", text);
    }

    /// 单测：mpv 未在 PATH → **WARN 非判红**，且措辞自限为「必要不充分条件」
    /// （禁表述成「未安装 mpv」这种会被当成事实的断言）。
    #[test]
    fn runtime_deps_warn_not_fail_when_mpv_absent() {
        let (lines, fatal) = render_runtime_deps(Ok("4.24.2".to_string()), &MpvProbe::NotFound, None);
        assert!(!fatal, "mpv 缺失是合法开发机状态（不打包，winget 引导），不应判红");
        let text = lines.join("\n");
        assert!(text.contains("[WARN] mpv 未在 PATH"), "{}", text);
        assert!(
            text.contains("必要不充分条件"),
            "措辞须自限：域层还会查 winget/scoop 常见路径，doctor 只查 PATH。{}",
            text
        );
        assert!(text.contains("winget install shinchiro.mpv"), "应给可执行安装提示。{}", text);
    }

    /// 单测：mpv 存在但不可执行 → WARN（路径在但跑不起来，禁当已安装）。
    #[test]
    fn runtime_deps_warn_when_mpv_not_executable() {
        let (lines, fatal) = render_runtime_deps(
            Ok("4.24.2".to_string()),
            &MpvProbe::Override(std::path::PathBuf::from("C:/x/mpv.exe")),
            Some(Err("系统找不到指定的路径。 (os error 3)".to_string())),
        );
        assert!(!fatal, "mpv 不可执行不应判红");
        let text = lines.join("\n");
        assert!(text.contains("[OK] mpv 路径覆盖（HERMITIX_MPV）"), "{}", text);
        assert!(text.contains("[WARN] mpv 存在但无法执行"), "{}", text);
    }

    /// 单测：编译干净 → None（doctor 维持既有输出）。
    #[test]
    fn classify_returns_none_when_compile_clean() {
        let out = "   Compiling hermitix-app v0.1.0 (D://ws//app)/n    Finished `test` profile [unoptimized] target(s) in 0.05s\n";
        assert!(classify_compile_failure(out).is_none());
    }
}

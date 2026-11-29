//! hermitix-xtask：M0 门禁工具（conflicts / check-headless / fmt-check / clippy / doctor / test）。
//!
//! 零外部依赖：argv 手写解析，TOML 手写解析（见 `manifest`）。
//! 用法：`cargo xtask <subcommand>`（别名定义见 WS/.cargo/config.toml）。

mod doctor;
mod manifest;
mod model;
mod report;
mod scanner;
mod workspace;

use std::path::{Path, PathBuf};
use std::process::Command;

use workspace::DEFAULT_TOOLCHAIN;

/// cargo test 的「窄口径」标志：出现任一即视为用户显式收敛范围。
///
/// 此时不再追加 `--workspace`——实测 `cargo test --workspace --test X` 会**静默忽略** --test
/// 跑全量（exit 101 也不告诉你范围没收敛），是个陷阱；对 devops 将来切「只跑指定 test target」
/// 的真门禁尤其致命。
const NARROWING_FLAGS: [&str; 9] = [
    "-p",
    "--package",
    "--test",
    "--lib",
    "--bin",
    "--bins",
    "--tests",
    "--manifest-path",
    "--exclude",
];

/// 程序入口：返回退出码。
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    std::process::exit(run(&args));
}

fn run(args: &[String]) -> i32 {
    match args.first().map(String::as_str) {
        Some("conflicts") => cmd_conflicts(),
        Some("check-headless") => cmd_check_headless(),
        Some("fmt-check") => cmd_fmt_check(),
        Some("clippy") => cmd_clippy(),
        Some("doctor") => cmd_doctor(),
        Some("test") => cmd_test(&args[1..]),
        Some(other) => {
            eprintln!("未知子命令：{}", other);
            print_usage();
            2
        }
        None => {
            print_usage();
            2
        }
    }
}

fn print_usage() {
    eprintln!(
        "用法：cargo xtask <子命令>\n\
         \n\
         子命令：\n\
         \x20 conflicts       对 13 个成员求值十一条门禁断言（R1-R8 / B1-B3），人读报告；全过 exit 0，任一不过 exit 1\n\
         \x20 check-headless  在 WS 跑 cargo check --workspace --no-default-features --features headless，透传退出码\n\
         \x20 fmt-check       在 WS 跑 cargo fmt --all -- --check，透传退出码\n\
         \x20 clippy          在 WS 跑 cargo clippy --workspace --all-targets -- -D warnings，透传退出码\n\
         \x20 doctor          环境自检（工具链 / rust-toolchain.toml / 路径解析 / 成员清单），exit 0 或 1\n\
         \x20 test [-p <crate>|--test <name>|-- <libtest args>]\n\
         \x20                 在 WS 跑 cargo test --workspace；`--` 之后原样转给 libtest，`--` 之前的参数原样转给 cargo；\n\
         \x20                 出现窄口径标志（-p/--package/--test/--lib/--bin/--bins/--tests/--manifest-path/--exclude）时自动去掉 --workspace\n\
         \x20 test --skip-gated [--path <dir>]\n\
         \x20                 禁跳扫描：扫描测试源码中的 ignore/skip-on-network 模式，命中即红 exit 1"
    );
}

/// conflicts：构建成员模型 → 纯函数求值 → 人读报告。
fn cmd_conflicts() -> i32 {
    let root = workspace::workspace_root();
    match workspace::build_model(&root) {
        Err(e) => {
            eprintln!("conflicts: 成员模型构建失败：{}", e);
            1
        }
        Ok(members) => {
            let reports = model::rule_reports(&members);
            print!("{}", report::render(&root, &members, &reports));
            if model::evaluate(&members).is_empty() {
                0
            } else {
                1
            }
        }
    }
}

/// 生效工具链：尊重调用方显式 override，否则用本地默认。
fn toolchain_in_effect() -> String {
    std::env::var("RUSTUP_TOOLCHAIN").unwrap_or_else(|_| DEFAULT_TOOLCHAIN.to_string())
}

/// 在 WS 跑一条 cargo 命令并透传退出码；--offline 位置由调用方按 cargo 语义摆放。
fn run_cargo(root: &Path, label: &str, args: &[&str]) -> i32 {
    println!(
        "xtask {}: cargo {}（工具链 {}）",
        label,
        args.join(" "),
        toolchain_in_effect()
    );
    let mut cmd = Command::new("cargo");
    cmd.args(args).current_dir(root);
    if std::env::var_os("RUSTUP_TOOLCHAIN").is_none() {
        cmd.env("RUSTUP_TOOLCHAIN", DEFAULT_TOOLCHAIN);
    }
    match cmd.status() {
        Ok(st) => {
            let code = st.code().unwrap_or(1);
            println!("xtask {}: 退出码 {}", label, code);
            code
        }
        Err(e) => {
            eprintln!("xtask {}: 启动 cargo 失败：{}", label, e);
            1
        }
    }
}

/// 在 WS 跑一条 cargo 命令并捕获输出（doctor 的红灯归类用）。
fn run_capture(root: &Path, args: &[&str]) -> std::io::Result<std::process::Output> {
    let mut cmd = Command::new("cargo");
    cmd.args(args).current_dir(root);
    if std::env::var_os("RUSTUP_TOOLCHAIN").is_none() {
        cmd.env("RUSTUP_TOOLCHAIN", DEFAULT_TOOLCHAIN);
    }
    cmd.output()
}

fn cmd_check_headless() -> i32 {
    run_cargo(
        &workspace::workspace_root(),
        "check-headless",
        &[
            "check",
            "--workspace",
            "--no-default-features",
            "--features",
            "headless",
            "--offline",
        ],
    )
}

fn cmd_fmt_check() -> i32 {
    // 注意：cargo fmt 的参数解析器不接受 --offline（实测报 unexpected argument），
    // rustfmt 本身是纯本地操作、不碰网络，故此处按 cargo fmt 的合法形参传 -- --check。
    run_cargo(
        &workspace::workspace_root(),
        "fmt-check",
        &["fmt", "--all", "--", "--check"],
    )
}

fn cmd_clippy() -> i32 {
    run_cargo(
        &workspace::workspace_root(),
        "clippy",
        &[
            "clippy",
            "--workspace",
            "--all-targets",
            "--offline",
            "--",
            "-D",
            "warnings",
        ],
    )
}

/// doctor：环境自检，任一硬检查不过 exit 1。
fn cmd_doctor() -> i32 {
    let root = workspace::workspace_root();
    let mut lines: Vec<String> = Vec::new();
    let mut ok = true;

    lines.push(format!("xtask doctor — 工作区 {}", root.display()));

    // 1) 路径解析
    match std::env::var_os("CARGO_MANIFEST_DIR") {
        Some(dir) => lines.push(format!(
            "[OK] CARGO_MANIFEST_DIR = {}",
            Path::new(&dir).display()
        )),
        None => {
            lines.push("[WARN] CARGO_MANIFEST_DIR 未设置，回退 exe 路径推断".to_string());
        }
    }
    let root_ok = root.join("Cargo.toml").is_file()
        && root.join("crates").is_dir()
        && root.join("app").is_dir();
    if root_ok {
        lines.push(format!("[OK] xtask → WS 路径解析：{}", root.display()));
    } else {
        ok = false;
        lines.push(format!(
            "[FAIL] xtask → WS 路径解析异常：{}",
            root.display()
        ));
    }

    // 2) 工具链
    lines.push(format!("[OK] 生效工具链：{}", toolchain_in_effect()));
    for (label, prog) in [("rustc", "rustc"), ("cargo", "cargo")] {
        let mut cmd = Command::new(prog);
        cmd.arg("--version");
        if std::env::var_os("RUSTUP_TOOLCHAIN").is_none() {
            cmd.env("RUSTUP_TOOLCHAIN", DEFAULT_TOOLCHAIN);
        }
        match cmd.output() {
            Ok(out) if out.status.success() => {
                let ver = String::from_utf8_lossy(&out.stdout).trim().to_string();
                lines.push(format!("[OK] {} --version：{}", label, ver));
            }
            Ok(out) => {
                ok = false;
                lines.push(format!(
                    "[FAIL] {} --version 退出码 {:?}",
                    label,
                    out.status.code()
                ));
            }
            Err(e) => {
                ok = false;
                lines.push(format!("[FAIL] 无法启动 {}：{}", label, e));
            }
        }
    }

    // 3) rust-toolchain.toml
    if root.join("rust-toolchain.toml").is_file() {
        lines.push("[OK] rust-toolchain.toml 存在".to_string());
    } else {
        ok = false;
        lines.push("[FAIL] rust-toolchain.toml 缺失".to_string());
    }

    // 4) 成员清单
    match workspace::build_model(&root) {
        Err(e) => {
            ok = false;
            lines.push(format!("[FAIL] 成员模型构建失败：{}", e));
        }
        Ok(members) => {
            lines.push(format!(
                "[OK] 成员 Cargo.toml 全部可解析：{} 个",
                members.len()
            ));
            if members.len() == 13 {
                lines.push("[OK] 成员数量 = 13（12 crate + app）".to_string());
            } else {
                ok = false;
                lines.push(format!("[FAIL] 成员数量 = {}，期望 13", members.len()));
            }
            for m in &members {
                let src = root
                    .join(m.manifest_path.trim_end_matches("Cargo.toml"))
                    .join("src");
                if src.is_dir() {
                    let dev = m.deps.iter().filter(|d| d.is_dev).count();
                    lines.push(format!(
                        "[OK] {}（{}）src 存在，入口 {} 行，特性 {} 个，依赖 {} 条（dev {} 条）",
                        m.name,
                        m.kind.label(),
                        m.main_rs_lines,
                        m.features.len(),
                        m.deps.len(),
                        dev
                    ));
                } else {
                    ok = false;
                    lines.push(format!("[FAIL] {} src 目录缺失：{}", m.name, src.display()));
                }
            }
        }
    }

    // 5) 测试代码编译状态：编译干净时不做任何额外输出（维持既有 doc-scan 输出）；
    //    编译失败时归类为「测试代码编译失败」，给 target 名 + 诊断 + 行动提示。
    match run_capture(&root, &["test", "--workspace", "--no-run", "--offline"]) {
        Err(e) => {
            ok = false;
            lines.push(format!("[FAIL] 无法启动 cargo test --no-run：{}", e));
        }
        Ok(out) => {
            let text = format!(
                "{}{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
            match doctor::classify_compile_failure(&text) {
                None => {}
                Some(f) => {
                    ok = false;
                    lines.push(doctor::render_test_compile_failure(&f));
                }
            }
        }
    }

    println!("{}", lines.join("\n"));
    println!("结果：{}", if ok { "PASS" } else { "FAIL" });
    if ok {
        0
    } else {
        1
    }
}

/// test 子命令：跑测试，或 `--skip-gated` 禁跳扫描。
///
/// 形参：
/// - `cargo xtask test [-- <extra>]`：在 WS 跑 `cargo test --workspace`，`--` 之后原样转发；
/// - `cargo xtask test --skip-gated [--path <dir>]`：静态扫描 ignore/skip-on-network 模式。
fn cmd_test(args: &[String]) -> i32 {
    let mut scan = false;
    let mut custom_path: Option<String> = None;
    // cargo 级参数（`--` 之前）：原样转给 cargo，不再静默丢弃。
    let mut cargo_args: Vec<String> = Vec::new();
    // `--` 及其后的 libtest 参数：原样转发。
    let mut harness_args: Vec<String> = Vec::new();

    let mut idx = 0usize;
    while idx < args.len() {
        let a = &args[idx];
        idx += 1;
        match a.as_str() {
            "--skip-gated" => scan = true,
            "--path" => {
                if idx >= args.len() {
                    eprintln!("test: --path 缺少目录参数");
                    return 2;
                }
                custom_path = Some(args[idx].clone());
                idx += 1;
            }
            "--" => {
                // 原样转发（保留 `--` 分隔符）。
                harness_args = args[idx - 1..].to_vec();
                break;
            }
            other => cargo_args.push(other.to_string()),
        }
    }

    if scan {
        cmd_skip_gated(custom_path.as_deref())
    } else {
        let root = workspace::workspace_root();
        // 用户显式收敛范围（-p/--test/--bin/...）时不再追加 `--workspace`：
        // 实测 `cargo test --workspace --test X` 会静默忽略 --test 跑全量，是个陷阱。
        let narrowed = cargo_args.iter().any(|a| {
            NARROWING_FLAGS.contains(&a.as_str())
                || NARROWING_FLAGS
                    .iter()
                    .any(|f| a.starts_with(&format!("{}=", f)))
        });
        let mut extra: Vec<&str> = vec!["test"];
        if !narrowed {
            extra.push("--workspace");
        }
        extra.push("--offline");
        for a in &cargo_args {
            extra.push(a.as_str());
        }
        for a in &harness_args {
            extra.push(a.as_str());
        }
        run_cargo(&root, "test", &extra)
    }
}

/// `test --skip-gated`：扫描范围取 `--path`，缺省为宿主 workspace 的 crates/*/{src,tests} 与 app/{src,tests}。
fn cmd_skip_gated(custom_path: Option<&str>) -> i32 {
    let root = workspace::workspace_root();
    let roots: Vec<PathBuf> = match custom_path {
        Some(p) => vec![PathBuf::from(p)],
        None => scanner::default_scan_roots(&root),
    };
    if roots.is_empty() {
        println!("skip-gated scan: 无扫描根目录（工作区 {}）", root.display());
        return 0;
    }

    let outcome = scanner::scan_paths(&roots);
    for v in &outcome.violations {
        let shown = Path::new(&v.file)
            .strip_prefix(&root)
            .map(|r| r.display().to_string())
            .unwrap_or_else(|_| v.file.clone());
        println!("{}:{} [{}] {}", shown, v.line, v.rule.label(), v.excerpt);
    }

    if outcome.violations.is_empty() {
        println!(
            "skip-gated scan: PASS (0 violations, {} files scanned)",
            outcome.files_scanned
        );
        0
    } else {
        println!("skip-gated scan: {} violations", outcome.violations.len());
        1
    }
}

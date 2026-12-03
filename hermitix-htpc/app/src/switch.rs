//! Profile 切换 relaunch（Q1，05 §2.1「独立 Profile」终裁态的成员切换机制）。
//!
//! 机制口径：登录页成员列表点击非当前成员 → **先退后起** relaunch——旧实例
//! `request_graceful_quit`（GTK run loop 收尾）退场、宽限后以 `--profile=<name>`
//! 拉起继任实例。不在进程内热换 Profile：app 全部装配面（数据目录/连接池/会话
//! 桥）按启动期单 Profile 定型（02 §5.2），热换=全量重建， relaunch 是诚实路径。
//!
//! 与 P1-6 泄漏哨兵重启（`leak.rs`）同范式——先退后起、宽限 2s（APP_ID 单实例
//! 语义下「先起后退」会被旧主实例吞激活，见 leak 模块 doc）；差别仅在启动参数：
//! 本模块以 `args_with_profile` 重算 Profile 参数（后到者胜），泄漏重启原样继承。

use std::ffi::OsString;
use std::thread;
use std::time::Duration;

/// 继任实例拉起宽限：旧实例退出释放 APP_ID 单实例注册的宽限（先起后退会被
/// 单实例语义吞激活——P1-6 同证；2s 覆盖 GTK run loop 收尾到进程退尽）。
const SPAWN_DELAY: Duration = Duration::from_secs(2);

/// 切换用启动参数（纯函数）：原参数除 `--profile <v>` / `--profile=<v>` 族外
/// 全保留，末尾追加 `--profile=<name>`（后到者胜——重复指定以切换目标为准，
/// 解析顺序见 `hermitix_core::profile::resolve_name`）。
pub fn args_with_profile(current: &[OsString], name: &str) -> Vec<OsString> {
    let mut kept: Vec<OsString> = Vec::with_capacity(current.len() + 1);
    let mut args = current.iter().cloned();
    while let Some(arg) = args.next() {
        if arg == "--profile" {
            let _ = args.next(); // 吃掉其值：切换目标唯一
            continue;
        }
        if arg
            .to_str()
            .is_some_and(|text| text.starts_with("--profile="))
        {
            continue;
        }
        kept.push(arg);
    }
    kept.push(OsString::from(format!("--profile={name}")));
    kept
}

/// 切换执行（app 注入 `MemberSwitchFn`）：取当前 exe 失败=同步显式失败
/// （本进程不退场——退不动的切换比不切更糟）；继任拉起在宽限线程内异步完成，
/// 其失败只落 stderr（彼时旧实例已退，无 UI 可反馈）。
pub fn relaunch_with_profile(name: String) -> Result<(), String> {
    let exe = std::env::current_exe()
        .map_err(|error| format!("当前可执行路径取失败：{error}（无法切换 Profile）"))?;
    let args = args_with_profile(&std::env::args_os().collect::<Vec<_>>(), &name);
    hermitix_ui::request_graceful_quit();
    thread::spawn(move || {
        thread::sleep(SPAWN_DELAY);
        match std::process::Command::new(exe).args(&args).spawn() {
            Ok(child) => eprintln!(
                "[profile-switch] 继任实例已拉起：pid {}（Profile {name}）",
                child.id()
            ),
            Err(error) => eprintln!("[profile-switch] 继任实例拉起失败（Profile {name}）：{error}"),
        }
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsString;

    fn os(values: &[&str]) -> Vec<OsString> {
        values.iter().map(OsString::from).collect()
    }

    #[test]
    fn appends_profile_when_absent() {
        assert_eq!(
            args_with_profile(&os(&["app.exe"]), "grandpa"),
            os(&["app.exe", "--profile=grandpa"])
        );
    }

    #[test]
    fn replaces_separate_and_inline_profile_arguments() {
        assert_eq!(
            args_with_profile(
                &os(&["app.exe", "--profile", "kid", "--verbose"]),
                "grandpa"
            ),
            os(&["app.exe", "--verbose", "--profile=grandpa"]),
            "分体参数整对剔除，其余参数保序"
        );
        assert_eq!(
            args_with_profile(&os(&["app.exe", "--profile=kid", "x"]), "mom"),
            os(&["app.exe", "x", "--profile=mom"]),
            "内联参数单剔"
        );
    }

    #[test]
    fn repeated_profile_arguments_collapse_to_one_target() {
        assert_eq!(
            args_with_profile(&os(&["app.exe", "--profile", "a", "--profile=b"]), "dad"),
            os(&["app.exe", "--profile=dad"]),
            "重复指定全部剔除，切换目标唯一"
        );
    }

    #[test]
    fn lookalike_arguments_are_kept() {
        assert_eq!(
            args_with_profile(&os(&["app.exe", "--profilefoo", "--profile-suffix"]), "kid"),
            os(&[
                "app.exe",
                "--profilefoo",
                "--profile-suffix",
                "--profile=kid"
            ]),
            "仅精确匹配 --profile / --profile= 前缀，形似参数不误吞"
        );
    }
}

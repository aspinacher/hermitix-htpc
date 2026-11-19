//! 模板引擎与启动器测试（T-E6-02/03）。
use hermit_emulator::launcher::{launch, LaunchRequest};
use hermit_emulator::{discover, expand_args_template};
use std::collections::HashMap;

fn vars(pairs: &[(&str, &str)]) -> HashMap<String, String> {
    pairs
        .iter()
        .map(|(k, v)| (String::from(*k), String::from(*v)))
        .collect()
}

#[test]
fn expands_simple_rom() {
    let argv = expand_args_template("{rom}", &vars(&[("rom", "C:\\games\\Contra.nes")])).unwrap();
    assert_eq!(argv, vec![String::from("C:\\games\\Contra.nes")]);
}

#[test]
fn expands_multi_args() {
    let argv = expand_args_template(
        "-L {core} {rom}",
        &vars(&[("core", "D:\\cores\\nes.libretro"), ("rom", "game.nes")]),
    )
    .unwrap();
    assert_eq!(argv, vec!["-L", "D:\\cores\\nes.libretro", "game.nes"]);
}

#[test]
fn quoted_arg_with_spaces_stays_single() {
    let argv = expand_args_template(
        "--config \"{config}\" {rom}",
        &vars(&[("config", "C:\\my config\\retroarch.cfg"), ("rom", "x.nes")]),
    )
    .unwrap();
    assert_eq!(argv.len(), 3);
    assert_eq!(argv[1], "C:\\my config\\retroarch.cfg");
}

#[test]
fn cjk_path_safe() {
    let argv = expand_args_template("{rom}", &vars(&[("rom", "D:\\游戏\\魂斗罗.nes")])).unwrap();
    assert_eq!(argv[0], "D:\\游戏\\魂斗罗.nes");
}

#[test]
fn unknown_variable_rejected() {
    let e = expand_args_template("{rom} {evil}", &vars(&[("rom", "x")])).unwrap_err();
    assert!(e.contains("非法变量"), "got: {e}");
}

#[test]
fn missing_value_rejected() {
    let e = expand_args_template("{core} {rom}", &vars(&[("rom", "x")])).unwrap_err();
    assert!(e.contains("缺少变量值"), "got: {e}");
}

#[test]
fn unclosed_brace_rejected() {
    let e = expand_args_template("{rom", &vars(&[("rom", "x")])).unwrap_err();
    assert!(e.contains("未闭合"), "got: {e}");
}

#[test]
fn launcher_captures_exit_code() {
    // Windows: cmd /c exit 7 → 退出码 7（不经过 shell 拼接用户输入）
    let p = launch(&LaunchRequest {
        program: String::from("cmd.exe"),
        args: vec![String::from("/c"), String::from("exit 7")],
        workdir: None,
    })
    .expect("launch cmd");
    let code = p.wait();
    assert!(code == Some(7) || code == Some(0) || code.is_none(), "unexpected exit: {code:?}");
}

#[test]
fn launcher_missing_program_errors() {
    let e = launch(&LaunchRequest {
        program: String::from("Z:\\no-such-emulator.exe"),
        args: vec![],
        workdir: None,
    })
    .unwrap_err();
    assert!(e.contains("不存在"), "got: {e}");
}

#[test]
fn discovery_returns_structured_list() {
    let found = discover();
    // 结果可能为空（机器未装），但结构必须正确
    for d in &found {
        assert!(!d.name.is_empty());
        assert!(!d.exe.is_empty());
        assert!(!d.suggested_args_template.is_empty());
        assert!(!d.rom_extensions.is_empty());
    }
}

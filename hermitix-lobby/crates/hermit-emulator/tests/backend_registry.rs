//! 可插拔 backend 框架测试。
use hermit_emulator::backend::{make_launch_request, BackendRegistry};
use std::collections::HashMap;

#[test]
fn registry_has_default_backends() {
    let reg = BackendRegistry::with_defaults();
    let ids: Vec<&str> = reg.all().iter().map(|b| b.id()).collect();
    assert!(ids.contains(&"retroarch"), "retroarch must be registered");
    assert!(ids.contains(&"standalone"), "standalone must be registered");
}

#[test]
fn get_backend_by_id() {
    let reg = BackendRegistry::with_defaults();
    assert_eq!(reg.get("retroarch").unwrap().display_name(), "RetroArch");
    assert!(reg.get("nonexistent").is_none());
}

#[test]
fn standalone_launch_expands_rom() {
    let reg = BackendRegistry::with_defaults();
    let req = make_launch_request(&reg, "standalone", "C:\\fake\\mesen.exe", "{rom}", "NES", "C:\\games\\contra.nes", &HashMap::new());
    // exe 不存在 → 错误（registry 前置校验）
    assert!(req.is_err());
}

#[test]
fn standalone_launch_with_existing_program() {
    let reg = BackendRegistry::with_defaults();
    let exe = std::env::temp_dir().join(format!("hermit-fake-emu-{}.exe", std::process::id()));
    std::fs::write(&exe, b"fake").unwrap();
    let req = make_launch_request(
        &reg,
        "standalone",
        exe.to_string_lossy().as_ref(),
        "{rom}",
        "NES",
        "C:\\games\\contra.nes",
        &HashMap::new(),
    )
    .expect("should build");
    assert_eq!(req.args, vec![String::from("C:\\games\\contra.nes")]);
    let _ = std::fs::remove_file(&exe);
}

#[test]
fn retroarch_launch_requires_core() {
    let reg = BackendRegistry::with_defaults();
    let exe = std::env::temp_dir().join(format!("hermit-fake-ra-{}.exe", std::process::id()));
    std::fs::write(&exe, b"fake").unwrap();
    // 无 cores 目录 → 应报“未找到核心”
    let err = make_launch_request(
        &reg,
        "retroarch",
        exe.to_string_lossy().as_ref(),
        "-L {core} {rom}",
        "NES",
        "C:\\games\\contra.nes",
        &HashMap::new(),
    )
    .unwrap_err();
    assert!(err.contains("核心"), "got: {err}");
    let _ = std::fs::remove_file(&exe);
}

#[test]
fn retroarch_launch_with_explicit_core_var() {
    let reg = BackendRegistry::with_defaults();
    let exe = std::env::temp_dir().join(format!("hermit-fake-ra2-{}.exe", std::process::id()));
    std::fs::write(&exe, b"fake").unwrap();
    let core = std::env::temp_dir().join(format!("nestopia_libretro{}.dll", std::process::id()));
    std::fs::write(&core, b"fake-core").unwrap();

    let mut vars = HashMap::new();
    vars.insert(String::from("core"), core.to_string_lossy().to_string());
    let req = make_launch_request(
        &reg,
        "retroarch",
        exe.to_string_lossy().as_ref(),
        "-L {core} {rom}",
        "NES",
        "C:\\games\\contra.nes",
        &vars,
    )
    .expect("should build with explicit core");
    assert_eq!(req.args.len(), 3, "args: {:?}", req.args);
    assert_eq!(req.args[0], "-L");
    assert!(req.args[1].contains("nestopia_libretro"));
    assert_eq!(req.args[2], "C:\\games\\contra.nes");

    let _ = std::fs::remove_file(&exe);
    let _ = std::fs::remove_file(&core);
}

#[test]
fn discover_all_aggregates() {
    let reg = BackendRegistry::with_defaults();
    // 本机可能装了/没装模拟器，只验证不 panic 且结构合法
    let suggestions = reg.discover_all();
    for s in &suggestions {
        assert!(!s.backend.is_empty());
        assert!(!s.name.is_empty());
        assert!(!s.executable_path.is_empty());
    }
}

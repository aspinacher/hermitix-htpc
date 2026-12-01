//! hermitix 应用外壳。
//!
//! 纪律（02 §5 / R5）：app 不写业务逻辑——main.rs >300 行即重构信号，CI 行数门禁值守；
//! app 是唯一 feature hub（渠道特性 minimal/standard/full/headless 在本包汇总触发）。
//! GTK 全部收敛于 hermitix-ui（主文档裁决：core 不得出现 use gtk；app 不直接依赖 gtk 族）。

// 阅读/语音批 RT-2：朗读后端（BOO-14 app 层 SAPI 实现；端口与跟读态归
// hermitix-book tts.rs，本模块仅 Win32 出声三动作；真组装在 RT-4）。
#[cfg(feature = "book")]
mod speech;

fn main() -> hermitix_ui::glib::ExitCode {
    // 共享层常驻（非可选依赖）——渠道自证输出
    println!(
        "shared: {} {} {} {} {}",
        hermitix_core::CRATE_NAME,
        hermitix_net::CRATE_NAME,
        hermitix_cache::CRATE_NAME,
        hermitix_ui::CRATE_NAME,
        hermitix_settings::CRATE_NAME,
    );
    // 域层按渠道特性编译进（feature hub 唯一接线端）
    #[cfg(feature = "media")]
    println!("domain: {}", hermitix_media::CRATE_NAME);
    #[cfg(feature = "vision")]
    println!("domain: {}", hermitix_vision::CRATE_NAME);
    #[cfg(feature = "music")]
    println!("domain: {}", hermitix_music::CRATE_NAME);
    #[cfg(feature = "book")]
    println!("domain: {}", hermitix_book::CRATE_NAME);
    #[cfg(feature = "lobby")]
    println!("domain: {}", hermitix_lobby::CRATE_NAME);
    #[cfg(feature = "office")]
    println!("domain: {}", hermitix_office::CRATE_NAME);
    #[cfg(feature = "learn")]
    println!("domain: {}", hermitix_learn::CRATE_NAME);
    #[cfg(not(any(
        feature = "media",
        feature = "vision",
        feature = "music",
        feature = "book",
        feature = "lobby",
        feature = "office",
        feature = "learn"
    )))]
    println!("domain: (none enabled)");
    // 阅读/语音批 RT-2：朗读后端编译期接线（Win32 SAPI / 非 Windows 静音回落；
    // 贯穿 GTK 生命周期持有——出声动作零调用，真跟读组装在 RT-4 消费）。
    #[cfg(feature = "book")]
    let _speech_backend = speech::default_speech_output();
    // GTK4 壳层入口（05-前端实现详设 §9）；headless 渠道不解析 GUI 配置。
    #[cfg(not(feature = "headless"))]
    return run_gui();
    #[cfg(feature = "headless")]
    hermitix_ui::glib::ExitCode::SUCCESS
}

#[cfg(not(feature = "headless"))]
fn run_gui() -> hermitix_ui::glib::ExitCode {
    use std::cell::RefCell;
    use std::rc::Rc;

    use hermitix_core::config::ConfigStore;
    use hermitix_core::profile::Profile;

    let profile = match Profile::resolve() {
        Ok(profile) => profile,
        Err(error) => {
            eprintln!("hermitix-ui Profile 解析失败：{error}");
            return hermitix_ui::glib::ExitCode::FAILURE;
        }
    };
    let store = match ConfigStore::load(&profile) {
        Ok(store) => store,
        Err(error) => {
            eprintln!("hermitix-ui 配置加载失败：{error}");
            return hermitix_ui::glib::ExitCode::FAILURE;
        }
    };
    let appearance = store.config().appearance;
    let startup_status = if store.warnings().is_empty() {
        format!("Profile {} · 外观配置已加载", profile.name())
    } else {
        format!("配置警告：{}", store.warnings().join("；"))
    };
    let store = Rc::new(RefCell::new(store));
    let inject_save_failure = std::env::var_os("HERMITIX_UI_SMOKE_FAIL_SAVE").is_some();
    hermitix_ui::run(appearance, Some(startup_status), move |appearance| {
        if inject_save_failure {
            return Err("冒烟注入：配置不可写".to_string());
        }
        store
            .borrow_mut()
            .save_appearance(appearance)
            .map_err(|error| error.to_string())
    })
}

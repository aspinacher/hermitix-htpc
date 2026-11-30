//! hermitix 应用外壳。
//!
//! 纪律（02 §5 / R5）：app 不写业务逻辑——main.rs >300 行即重构信号，CI 行数门禁值守；
//! app 是唯一 feature hub（渠道特性 minimal/standard/full/headless 在本包汇总触发）。
//! GTK 全部收敛于 hermitix-ui（主文档裁决：core 不得出现 use gtk；app 不直接依赖 gtk 族）。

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
    // GTK4 壳层入口（05-前端实现详设 §9）；headless 渠道不进主循环。
    #[cfg(not(feature = "headless"))]
    return hermitix_ui::run();
    #[cfg(feature = "headless")]
    hermitix_ui::glib::ExitCode::SUCCESS
}

//! hermitix 应用外壳（骨架阶段）。
//!
//! 纪律（02 §5 / R5）：app 不写业务逻辑——main.rs >300 行即重构信号，CI 行数门禁值守；
//! app 是唯一 feature hub（渠道特性 minimal/standard/full/headless 在本包汇总触发）。

fn main() {
    // 共享层常驻（非可选依赖）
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
}

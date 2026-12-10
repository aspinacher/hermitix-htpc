//! 构建期脚本：**仅渠道常量注入**（编译期 CHANNEL / FEED）。
//!
//! 规范依据：文档《代码目录与文件布局》——「`build.rs` 仅渠道常量注入（编译期 CHANNEL/FEED）；
//! **无 build.rs 的 crate 不留空文件**」；原型 P22「关于与更新」实现锚点——客户端更新检查走
//! **core::updater 渠道常量（CHANNEL/FEED 编译期注入，ADR-008），非服务端端点**。
//!
//! 口径：
//! - **CHANNEL**：由 Cargo feature 组合判定（`full` > `standard` > `minimal`；`headless` feature 优先）→
//!   注入 `HERMITIX_CHANNEL`；
//! - **FEED**：取构建机环境变量 `HERMITIX_FEED_URL`；**未设置 → 不注入** → core `feed_url()` 返回
//!   `None` → 「检查更新」**显式不可用**（「未配置更新源」，**禁编造 URL**）；
//! - **无第三方依赖**（只用 std；禁为此新增 build-dependencies）。

use std::env;

fn main() {
    println!("cargo:rerun-if-env-changed=HERMITIX_FEED_URL");
    println!("cargo:rerun-if-env-changed=HERMITIX_CHANNEL");

    // CHANNEL：显式环境变量优先（发布流水线可覆盖），否则按 feature 组合判定。
    let channel = match env::var("HERMITIX_CHANNEL") {
        Ok(value) if !value.trim().is_empty() => value.trim().to_string(),
        _ => detect_channel(),
    };
    println!("cargo:rustc-env=HERMITIX_CHANNEL={channel}");

    // FEED：仅在构建机显式提供时注入（缺失 -> 运行时「未配置更新源」）。
    if let Ok(feed) = env::var("HERMITIX_FEED_URL") {
        let feed = feed.trim();
        if !feed.is_empty() {
            println!("cargo:rustc-env=HERMITIX_FEED_URL={feed}");
        }
    }
}

/// 按 Cargo feature 组合判定渠道（编译期；与 core `channel_label` 的域集口径同源）。
fn detect_channel() -> String {
    if env::var_os("CARGO_FEATURE_HEADLESS").is_some() {
        return "headless".to_string();
    }
    if env::var_os("CARGO_FEATURE_FULL").is_some() {
        return "full".to_string();
    }
    if env::var_os("CARGO_FEATURE_STANDARD").is_some() {
        return "standard".to_string();
    }
    if env::var_os("CARGO_FEATURE_MINIMAL").is_some() {
        return "minimal".to_string();
    }
    "custom".to_string()
}

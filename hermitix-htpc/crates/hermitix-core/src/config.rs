//! 本地配置 DTO 与小步 ConfigStore（02 §4.3/§5.3，05 §9.3）。
//!
//! 本批只解释并更新 `[theme].mode/font_scale`，不是通用 TOML 解析器。其余键、注释与
//! Section 在保存时保留；非法外观值按 Profile 默认值回退并记录警告。写入采用同目录
//! 临时文件 + 备份恢复，避免崩溃时把唯一配置截成空文件。watch 热重载与防抖另批接入。

pub mod parser;
pub mod prefs;
pub mod store;

pub use prefs::{
    Appearance, FontScale, LeakSentinelPrefs, ParentalPrefs, ReaderPrefs, Theme, TtsPrefs,
};
pub use store::{Config, ConfigError, ConfigStore};

#[path = "config/tests.rs"]
#[cfg(test)]
mod tests;
// ⑳轮（rule-22 按主题拆分）：[network] 段测试独立成文件（母册 tests.rs 留指针）。
mod tests_network;

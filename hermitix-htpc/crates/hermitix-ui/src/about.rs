//! 「关于」区上下文（㊴轮 · Q-P50a）：**app 版本 + 渠道**（由 app 注入）。
//!
//! 纪律：
//! - UI crate **无 app 的 feature** → **不可自判渠道**（禁在 UI 侧猜编译期渠道）；
//! - **版本**取 app 包版本（此前 UI 侧用 `env!("CARGO_PKG_VERSION")` 显示的是 UI crate 版本，
//!   与用户实际运行的 app 不一致 → 由 app 注入修正）；
//! - 注入值原样呈现（**禁 UI 二次拼装**）。

/// 「关于」区上下文（app 组装层注入）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AboutContext {
    /// app 包版本（例：`0.1.0`）。
    pub version: String,
    /// 客户端渠道（`minimal` / `standard` / `full` / `custom`）。
    pub channel: String,
    /// ㊿+1轮（Q-P50b）：**更新源**（编译期 FEED；`None` = 未配置 → 检查更新不可用）。
    pub update_feed: Option<String>,
}

#[cfg(test)]
mod tests {
    /// 反例：渠道/版本**由 app 注入**（UI 侧不自判）——上下文可原样携带。
    #[test]
    fn about_context_carries_injected_version_and_channel() {
        let context = super::AboutContext {
            version: "0.1.0".to_string(),
            channel: "standard".to_string(),
            update_feed: None,
        };
        assert_eq!(context.version, "0.1.0");
        assert_eq!(context.channel, "standard");
        assert_eq!(
            context.update_feed, None,
            "更新源缺失时须为 None（禁编造 URL）"
        );
    }
}

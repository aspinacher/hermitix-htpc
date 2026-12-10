//! 客户端**更新机制**判据（㊿+1轮 · Q-P50b；rule-22 按主题拆分）。
//!
//! 规范依据（**非自造**）：
//! - 原型 P22「关于与更新」实现锚点：客户端更新检查走 **core::updater 渠道常量**
//!   （**CHANNEL/FEED 编译期注入，ADR-008**），**非服务端端点**；更新包 EV 证书校验
//!   **B-14 已终签降级态（无证书走自签通道）**；
//! - 文档《代码目录与文件布局》：`hermitix-core` 应有 **`updater.rs`（EV 词表映射）**；
//!   **`build.rs` 仅渠道常量注入**（编译期 CHANNEL/FEED；无 build.rs 的 crate 不留空文件）。
//!
//! 本模块口径：
//! - **渠道**与**更新源（FEED）**都是**编译期常量**（由 app crate 的 `build.rs` 注入）；
//!   未注入 FEED → **更新检查不可用**（显式「未配置更新源」，**禁编造 URL**）；
//! - **EV 词表映射**：证书标识在词表 → 允许；不在 → **降级自签通道**（终签降级态）；
//! - 判据唯一真相在此；**不发起网络请求**（更新包拉取与安装链另立，登记待补）。

/// 客户端**渠道**（编译期常量；与 app feature 组合对应）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Channel {
    /// 仅媒体域（壳层验证用途）。
    Minimal,
    /// 首发稳定渠道（media + vision + lobby）。
    Standard,
    /// 全域渠道（media + vision + music + book + lobby + office + learn）。
    Full,
    /// 无 GUI 渠道。
    Headless,
    /// 渠道未知（编译期未注入 → 诚实不猜）。
    Custom,
}

impl Channel {
    /// 渠道键（与编译期常量同名）。
    pub fn key(self) -> &'static str {
        match self {
            Channel::Minimal => "minimal",
            Channel::Standard => "standard",
            Channel::Full => "full",
            Channel::Headless => "headless",
            Channel::Custom => "custom",
        }
    }

    /// 解析渠道（严格；未知 → `Custom`，**禁编造**）。
    pub fn parse(raw: &str) -> Channel {
        match raw.trim().to_ascii_lowercase().as_str() {
            "minimal" => Channel::Minimal,
            "standard" => Channel::Standard,
            "full" => Channel::Full,
            "headless" => Channel::Headless,
            _ => Channel::Custom,
        }
    }

    /// 当前编译期渠道（`HERMITIX_CHANNEL` 未注入 → `Custom`）。
    pub fn current() -> Channel {
        match option_env!("HERMITIX_CHANNEL") {
            Some(raw) => Channel::parse(raw),
            None => Channel::Custom,
        }
    }
}

/// 当前编译期**更新源**（`HERMITIX_FEED_URL`；未注入 → `None` = **未配置更新源**）。
pub fn feed_url() -> Option<&'static str> {
    option_env!("HERMITIX_FEED_URL")
        .map(str::trim)
        .filter(|value| !value.is_empty())
}

/// EV 证书校验**判定**（B-14 终签降级态）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EvVerdict {
    /// 证书标识在词表内 → 允许。
    Allowed,
    /// 词表内无匹配（无证书 / 未知标识）→ **降级自签通道**（终签降级态）。
    SelfSignedFallback,
}

/// EV 证书**词表映射**（纯函数，唯一真相）：证书标识命中词表 → 允许；否则 → 降级自签。
///
/// - `certificate_id`：更新包携带的证书标识（空 → 视为无证书 → 降级）；
/// - `wordlist`：编译期/运行期提供的**允许词表**（空 → 一律降级）。
pub fn ev_verdict(certificate_id: &str, wordlist: &[&str]) -> EvVerdict {
    let certificate_id = certificate_id.trim();
    if certificate_id.is_empty() {
        return EvVerdict::SelfSignedFallback;
    }
    if wordlist
        .iter()
        .any(|entry| entry.trim().eq_ignore_ascii_case(certificate_id))
    {
        EvVerdict::Allowed
    } else {
        EvVerdict::SelfSignedFallback
    }
}

/// 「检查更新」**可用性**文案（纯函数；无更新源 → 明确不可用，**禁假成功**）。
pub fn update_check_available_text(feed: Option<&str>) -> String {
    match feed {
        Some(url) if !url.trim().is_empty() => format!("更新源：{url}"),
        _ => "未配置更新源（构建期未注入 FEED）· 检查更新不可用".to_string(),
    }
}

#[cfg(test)]
mod tests {
    /// 渠道判据（正例四档 + 反例：未知 → `custom`，禁编造）。
    #[test]
    fn channel_parse_covers_known_and_unknown() {
        assert_eq!(super::Channel::parse("standard"), super::Channel::Standard);
        assert_eq!(super::Channel::parse("  FULL "), super::Channel::Full);
        assert_eq!(super::Channel::parse("minimal"), super::Channel::Minimal);
        assert_eq!(super::Channel::parse("headless"), super::Channel::Headless);
        assert_eq!(super::Channel::parse("beta"), super::Channel::Custom);
        assert_eq!(super::Channel::Custom.key(), "custom");
    }

    /// EV 词表映射（正例：命中 → 允许；反例：未命中/空证书/空词表 → 降级自签）。
    #[test]
    fn ev_verdict_falls_back_when_not_in_wordlist() {
        assert_eq!(
            super::ev_verdict("EV-ABC", &["EV-ABC", "EV-XYZ"]),
            super::EvVerdict::Allowed
        );
        assert_eq!(
            super::ev_verdict("ev-abc", &["EV-ABC"]),
            super::EvVerdict::Allowed
        );
        assert_eq!(
            super::ev_verdict("EV-OTHER", &["EV-ABC"]),
            super::EvVerdict::SelfSignedFallback
        );
        assert_eq!(
            super::ev_verdict("", &["EV-ABC"]),
            super::EvVerdict::SelfSignedFallback
        );
        assert_eq!(
            super::ev_verdict("EV-ABC", &[]),
            super::EvVerdict::SelfSignedFallback
        );
    }

    /// 可用性文案（正例：有 FEED → 展示；反例：无 FEED → 明确不可用，禁假成功）。
    #[test]
    fn update_check_text_marks_missing_feed() {
        assert!(super::update_check_available_text(Some("https://f/x.json"))
            .contains("https://f/x.json"));
        let missing = super::update_check_available_text(None);
        assert!(missing.contains("未配置更新源"), "{missing}");
        assert!(missing.contains("不可用"), "{missing}");
    }
}

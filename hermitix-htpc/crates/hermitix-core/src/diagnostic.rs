//! 诊断报告**摘要生成 + 脱敏过滤器**（㊺轮 · Q-P50d；rule-22 按主题拆分）。
//!
//! 规范依据（**非自造**）：
//! - 05 §6.8：报告内容 = 版本/渠道/Profile 名/服务端地址/能力集摘要/DB 完整性/同步游标/
//!   错误码直方图/panic.log 摘要（脱敏）；导出前过**脱敏过滤器**（02 §7：路径/token/URL query 一律抹除）；
//! - 02 §A5:13：脱敏过滤器抹除**本地路径**、**预签名 URL query**（含签名）、文件名中的**手机号**模式；
//!   保留：版本号 + 渠道 + Profile 名 + 服务端地址 + 栈顶三帧；
//! - 04 排障与恢复:10：报告**不含** token/路径/链接敏感参数。
//!
//! 本轮口径（诚实边界）：
//! - **可得字段**（版本/渠道/Profile 名/服务端地址/能力集摘要）→ 采集并输出；
//! - **暂不可得字段**（DB 完整性/同步游标/错误码直方图/栈顶三帧 → 依赖 `cache::quick_check`、
//!   panic hook 等**尚未落地**的能力）→ 显式标注「未采集」，**禁编造**；
//! - **姓名模式脱敏**：需词典/规则来源，**无权威来源 → 本轮不猜**，登记待补（手机号已抹）。

/// 诊断报告的**采集事实**（结构化输入；字段全 `Option`，未知即 None → 禁编造）。
#[derive(Debug, Clone, PartialEq, Default)]
pub struct DiagnosticFacts {
    /// app 版本。
    pub version: Option<String>,
    /// 客户端渠道（`minimal`/`standard`/`full`/`custom`）。
    pub channel: Option<String>,
    /// Profile 名（家庭成员）。
    pub profile_name: Option<String>,
    /// 服务端地址。
    pub server_url: Option<String>,
    /// 能力集摘要（编译期 feature 列表）。
    pub capabilities: Vec<String>,
}

/// 脱敏占位符（统一文案，便于测试断言）。
pub const REDACTED: &str = "[REDACTED]";

/// 路径占位符。
pub const REDACTED_PATH: &str = "[PATH]";

/// 手机号占位符。
pub const REDACTED_PHONE: &str = "[PHONE]";

/// 文本**脱敏**（纯函数，唯一真相）：抹除本地路径 / 预签名 URL query / token 值 / 手机号。
///
/// 规则（按空白分词 → 逐词处理，**保留非敏感上下文**）：
/// - 含 `?` 的 URL → 抹除 query 部分（`?` 之后全抹）；
/// - 含 `=` 且键名含 `token`/`password`/`pin_hash`/`secret`/`key` → 抹值；
/// - 形如本地路径（Windows 盘符 `X:\` 或以 `/` 开头且非纯 `/`）→ 整词抹为 `[PATH]`；
/// - 连续 11 位、以 `1` 开头（中国手机号号段）→ 抹为 `[PHONE]`。
///
/// **不猜姓名模式**（无权威词典/规则来源 → 登记待补，禁启发式误伤正文）。
pub fn redact_text(text: &str) -> String {
    text.split_whitespace()
        .map(redact_token)
        .collect::<Vec<_>>()
        .join(" ")
}

/// 单词脱敏（纯函数；`redact_text` 的单元）。
fn redact_token(token: &str) -> String {
    // 1) 预签名 URL query（含签名）→ 抹 query。
    if let Some(index) = token.find('?') {
        return format!("{}{}", &token[..index], REDACTED);
    }
    // 2) token/密码类键值 → 抹值。
    if let Some(index) = token.find('=') {
        let key = token[..index].to_ascii_lowercase();
        if [
            "token", "password", "pin_hash", "secret", "api_key", "apikey",
        ]
        .iter()
        .any(|needle| key.contains(needle))
        {
            return format!("{}{}{}", &token[..index], "=", REDACTED);
        }
    }
    // 3) 本地路径（Windows 盘符 / POSIX 绝对路径）→ 整词抹除。
    if looks_like_local_path(token) {
        return REDACTED_PATH.to_string();
    }
    // 4) 中国手机号（1 开头 11 位）→ 抹除。
    if looks_like_phone(token) {
        return REDACTED_PHONE.to_string();
    }
    token.to_string()
}

/// 是否像本地路径（纯函数）。
fn looks_like_local_path(token: &str) -> bool {
    let bytes = token.as_bytes();
    // Windows 盘符：`C:\...` / `C:/...`
    if bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && (bytes[2] == b'\\' || bytes[2] == b'/')
    {
        return true;
    }
    // POSIX 绝对路径（至少两级，且非 URL `http://` / `https://`）。
    token.starts_with('/') && token.len() > 1 && !token.starts_with("//")
}

/// 是否像中国手机号（纯函数；11 位、以 1 开头、次位 3~9）。
fn looks_like_phone(token: &str) -> bool {
    let digits: Vec<char> = token.chars().filter(|ch| ch.is_ascii_digit()).collect();
    if digits.len() != token.len() || digits.len() != 11 {
        return false;
    }
    digits[0] == '1' && ('3'..='9').contains(&digits[1])
}

/// 诊断报告**摘要**（纯函数，唯一真相）：按 05 §6.8 字段顺序装配。
///
/// - **可得字段** → 采集值；缺失 → `未知`（禁编造）；
/// - **暂不可得字段** → 显式标注「未采集（依赖 …）」；
/// - 全文**过脱敏过滤器**（路径/token/URL query/手机号抹除）。
pub fn diagnostic_summary(facts: &DiagnosticFacts) -> String {
    let mut lines: Vec<String> = Vec::new();
    lines.push(format!("版本：{}", field(&facts.version)));
    lines.push(format!("渠道：{}", field(&facts.channel)));
    lines.push(format!("Profile：{}", field(&facts.profile_name)));
    lines.push(format!("服务端地址：{}", field(&facts.server_url)));
    lines.push(format!(
        "能力集摘要：{}",
        if facts.capabilities.is_empty() {
            "未知".to_string()
        } else {
            facts.capabilities.join(", ")
        }
    ));
    lines.push("DB 完整性：未采集（依赖 hermitix-cache quick_check/rebuild 落地）".to_string());
    lines.push("同步游标：未采集（依赖同步引擎暴露游标）".to_string());
    lines.push("错误码直方图：未采集（依赖错误码埋点落地）".to_string());
    lines.push("栈顶三帧：未采集（依赖 panic hook 落 panic.log 落地）".to_string());
    redact_text(&lines.join("\n"))
}

/// 字段取值（None → `未知`，**禁编造**）。
fn field(value: &Option<String>) -> String {
    match value {
        Some(text) if !text.trim().is_empty() => text.trim().to_string(),
        _ => "未知".to_string(),
    }
}

#[cfg(test)]
mod tests {
    /// 脱敏过滤器（正例：路径/URL query/token 值/手机号被抹；反例：非敏感内容**原样保留**）。
    #[test]
    fn redact_text_removes_sensitive_parts_only() {
        let raw = "版本 0.1.0 路径 C:\\Users\\dad\\app.log URL https://h/x?sig=abc token=tok123 手机 13800138000 保留 段落";
        let out = super::redact_text(raw);
        assert!(out.contains("版本 0.1.0"), "非敏感内容保留：{out}");
        assert!(out.contains("保留 段落"), "非敏感内容保留：{out}");
        assert!(!out.contains("Users"), "本地路径必须抹除：{out}");
        assert!(!out.contains("sig=abc"), "URL query 必须抹除：{out}");
        assert!(!out.contains("tok123"), "token 值必须抹除：{out}");
        assert!(!out.contains("13800138000"), "手机号必须抹除：{out}");
    }

    /// 诊断摘要（正例：可得字段出现；反例：不可得字段**显式标注未采集**，禁编造）。
    #[test]
    fn diagnostic_summary_marks_unavailable_fields() {
        let facts = super::DiagnosticFacts {
            version: Some("0.1.0".to_string()),
            channel: Some("standard".to_string()),
            profile_name: Some("dad".to_string()),
            server_url: Some("http://10.0.0.1:8080".to_string()),
            capabilities: vec!["media".to_string(), "vision".to_string()],
        };
        let summary = super::diagnostic_summary(&facts);
        assert!(summary.contains("版本：0.1.0"), "{summary}");
        assert!(summary.contains("渠道：standard"), "{summary}");
        assert!(summary.contains("Profile：dad"), "{summary}");
        assert!(summary.contains("能力集摘要：media, vision"), "{summary}");
        assert!(summary.contains("DB 完整性：未采集"), "禁编造：{summary}");
        assert!(summary.contains("栈顶三帧：未采集"), "禁编造：{summary}");
        // 反例：字段缺失 → `未知`（禁编造）。
        let empty = super::diagnostic_summary(&super::DiagnosticFacts::default());
        assert!(empty.contains("版本：未知"), "禁编造：{empty}");
    }
}

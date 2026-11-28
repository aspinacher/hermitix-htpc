//! 日志脱敏（T-E0-06）：隐藏 Bearer 令牌与长十六进制串（Steam Web API Key 等场景）。

pub fn redact_secrets(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut hide_next = false;
    for (i, word) in input.split_whitespace().enumerate() {
        if i > 0 {
            out.push_str(" ");
        }
        if hide_next {
            out.push_str("[REDACTED]");
            hide_next = false;
            continue;
        }
        if word == "Bearer" {
            out.push_str(word);
            hide_next = true;
            continue;
        }
        let is_long_hex = word.len() >= 32 && word.chars().all(|c| c.is_ascii_hexdigit());
        if is_long_hex {
            out.push_str("[REDACTED]");
            continue;
        }
        out.push_str(word);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_bearer_tokens() {
        let s = redact_secrets("Authorization: Bearer abc.def.ghi");
        assert_eq!(s, "Authorization: Bearer [REDACTED]");
    }

    #[test]
    fn redacts_long_hex_keys() {
        let key = "A".repeat(32);
        let s = redact_secrets(key.as_str());
        assert_eq!(s, "[REDACTED]");
    }

    #[test]
    fn keeps_normal_text() {
        assert_eq!(redact_secrets("hello world"), "hello world");
    }
}

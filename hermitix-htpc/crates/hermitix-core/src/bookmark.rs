//! 位置型书签**展示判据**（㊲轮 · Q-P17d；rule-22 按主题拆分自 router.rs）。
//!
//! 口径：
//! - 时间：`mm:ss`（<1h）/ `h:mm:ss`（≥1h）；负值 → `--:--`（禁显示负秒）；
//! - 标题：None/全空白 → 「用户书签」（**禁空串占位**）。
//!
//! 判据唯一真相在此；`router` 模块 re-export（调用方路径 `hermitix_core::router::*` 零改动）。

/// ㊲轮（Q-P17d）：书签位置**时间文案**（纯函数，唯一真相）。
///
/// 口径：`mm:ss`（<1h）/ `h:mm:ss`（≥1h）；负值 → `--:--`（禁显示负秒）。
pub fn bookmark_time_text(secs: i64) -> String {
    if secs < 0 {
        return "--:--".to_string();
    }
    let hours = secs / 3600;
    let minutes = (secs % 3600) / 60;
    let seconds = secs % 60;
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes:02}:{seconds:02}")
    }
}

/// ㊲轮（Q-P17d）：书签**标题文案**（纯函数；None/空 → 「用户书签」，禁空串占位）。
pub fn bookmark_title_text(title: Option<&str>) -> String {
    match title.map(str::trim).filter(|value| !value.is_empty()) {
        Some(value) => value.to_string(),
        None => "用户书签".to_string(),
    }
}

#[cfg(test)]
mod tests {
    /// ㊲轮（Q-P17d）：书签时间/标题文案（正例 + 反例：负秒 → `--:--`；空标题 → 「用户书签」）。
    #[test]
    fn bookmark_text_covers_time_and_title_rules() {
        assert_eq!(super::bookmark_time_text(0), "00:00");
        assert_eq!(super::bookmark_time_text(83), "01:23");
        assert_eq!(super::bookmark_time_text(3723), "1:02:03");
        assert_eq!(super::bookmark_time_text(-5), "--:--");
        assert_eq!(super::bookmark_title_text(Some("沙虫初现")), "沙虫初现");
        assert_eq!(super::bookmark_title_text(None), "用户书签");
        assert_eq!(super::bookmark_title_text(Some("   ")), "用户书签");
    }
}

//! 章节文案判据（㊿+3轮 · Q-P17c-B；rule-22 按主题拆分）。
//!
//! 口径：
//! - 章节行副行 = `00:00 - 00:18`（原型 media.detail「章节」Tab）→ **mm:ss**；
//! - **与书签口径不同**（书签是 `01:22:08` 的 hh:mm:ss，见 `bookmark::bookmark_time_text`）→
//!   本模块**独立**判据，禁混用；
//! - 负值/非有限 → **回退 `00:00`**（禁编造、禁 panic）。

/// 章节时间文案（纯函数；`mm:ss`，超过 99 分钟仍按分钟累计，如 `100:05`）。
pub fn chapter_time_text(seconds: f64) -> String {
    if !seconds.is_finite() || seconds < 0.0 {
        return "00:00".to_string();
    }
    let total = seconds.floor() as i64;
    let minutes = total / 60;
    let secs = total % 60;
    format!("{minutes:02}:{secs:02}")
}

/// 章节区间文案（纯函数；`00:00 - 00:18`；任一端缺失 → 只显示已知端）。
pub fn chapter_range_text(start_seconds: Option<f64>, end_seconds: Option<f64>) -> String {
    match (start_seconds, end_seconds) {
        (Some(start), Some(end)) => {
            format!("{} - {}", chapter_time_text(start), chapter_time_text(end))
        }
        (Some(start), None) => chapter_time_text(start),
        (None, Some(end)) => chapter_time_text(end),
        (None, None) => "00:00".to_string(),
    }
}

#[cfg(test)]
mod tests {
    /// 章节时间文案（正例：mm:ss；反例：负值/非有限 → 回退，不 panic）。
    #[test]
    fn chapter_time_text_uses_minute_second_format() {
        assert_eq!(super::chapter_time_text(0.0), "00:00");
        assert_eq!(super::chapter_time_text(18.4), "00:18");
        assert_eq!(super::chapter_time_text(65.0), "01:05");
        assert_eq!(super::chapter_time_text(6005.0), "100:05");
        assert_eq!(super::chapter_time_text(-1.0), "00:00");
        assert_eq!(super::chapter_time_text(f64::NAN), "00:00");
    }

    /// 区间文案（正例：两端齐全；反例：缺失端 → 只显示已知端，禁编造）。
    #[test]
    fn chapter_range_text_handles_missing_ends() {
        assert_eq!(
            super::chapter_range_text(Some(0.0), Some(18.0)),
            "00:00 - 00:18"
        );
        assert_eq!(super::chapter_range_text(Some(18.0), None), "00:18");
        assert_eq!(super::chapter_range_text(None, Some(18.0)), "00:18");
        assert_eq!(super::chapter_range_text(None, None), "00:00");
    }
}

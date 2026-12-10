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
/// ㊷轮（Q-P17b）：版本行**副标题**（纯函数，唯一真相）。
///
/// 口径：`体积 · 分辨率 · 编码`（按可得项拼接，缺项省略）；全缺 → 空串（**禁**「未知」占位）。
pub fn media_version_subtitle(
    file_size: Option<i64>,
    width: Option<i64>,
    height: Option<i64>,
    codec_video: Option<&str>,
    codec_audio: Option<&str>,
) -> String {
    let mut parts: Vec<String> = Vec::new();
    if let Some(size) = file_size.filter(|value| *value > 0) {
        parts.push(file_size_text(size));
    }
    if let (Some(width), Some(height)) = (width, height) {
        if width > 0 && height > 0 {
            parts.push(format!("{width}×{height}"));
        }
    }
    for codec in [codec_video, codec_audio].into_iter().flatten() {
        let codec = codec.trim();
        if !codec.is_empty() {
            parts.push(codec.to_string());
        }
    }
    parts.join(" · ")
}

/// ㊷轮（Q-P17b）：文件体积文案（纯函数；1024 进制，一位小数）。
pub fn file_size_text(bytes: i64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let value = bytes as f64;
    if value >= GB {
        format!("{:.1} GB", value / GB)
    } else if value >= MB {
        format!("{:.1} MB", value / MB)
    } else if value >= KB {
        format!("{:.1} KB", value / KB)
    } else {
        format!("{bytes} B")
    }
}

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
    /// ㊷轮（Q-P17b）：版本副标题/体积文案（正例 + 反例：全缺 → 空串，禁「未知」占位）。
    #[test]
    fn version_subtitle_omits_missing_parts() {
        assert_eq!(
            super::media_version_subtitle(
                Some(65_536_000_000),
                Some(3840),
                Some(2160),
                Some("HEVC"),
                None
            ),
            "61.0 GB · 3840×2160 · HEVC"
        );
        assert_eq!(
            super::media_version_subtitle(None, None, None, None, None),
            ""
        );
        assert_eq!(super::file_size_text(1024), "1.0 KB");
        assert_eq!(super::file_size_text(900), "900 B");
    }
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

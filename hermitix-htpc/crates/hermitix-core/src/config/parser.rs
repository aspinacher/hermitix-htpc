// core config parser (rule-22 split)
use super::prefs::*;
use super::store::{Config, ConfigError};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub fn default_source(config: Config) -> String {
    format!(
        "version = 5\nlanguage = \"zh-CN\"\n\n[theme]\nmode = \"{}\"\nfont_scale = {}\n",
        config.appearance.theme.as_str(),
        config.appearance.font_scale.as_str()
    )
}

pub fn parse_config(source: &str, mut config: Config) -> (Config, Vec<String>) {
    let mut warnings = Vec::new();
    let mut in_theme = false;
    let mut in_network = false;
    let mut in_reader = false;
    let mut in_tts = false;
    let mut in_leak_sentinel = false;
    let mut in_parental = false;
    let mut in_shell = false;
    let mut seen_reader = false;
    let mut seen_tts = false;
    let mut seen_leak_sentinel = false;
    let mut seen_parental = false;
    let mut seen_shell = false;
    // [book]/[tts] 段累积（整节键齐才 Some；缺键/非法 → warning 段丢弃，
    // app 侧回落域缺省——core 不自备缺省值，反硬编码纪律）。
    let mut rd_font: Option<f32> = None;
    let mut rd_line: Option<f32> = None;
    let mut rd_margin: Option<f32> = None;
    let mut rd_theme: Option<String> = None;
    let mut tts_rate: Option<f32> = None;
    let mut tts_volume: Option<f32> = None;
    // [leak_sentinel] 段累积（P1-6：整节键齐才 Some=哨兵启用；段头缺席静默 None）。
    let mut ls_sample: Option<u64> = None;
    let mut ls_window: Option<u64> = None;
    let mut ls_slope: Option<u64> = None;
    let mut ls_cooldown: Option<u64> = None;
    // [shell] 段累积（Q1 余项：单键原样承接，非法/空值 → warning 后按未记录）。
    let mut sh_domain: Option<String> = None;
    // 09 轮：域内路由记录（与域记录并存，两个粒度两个事实；词汇校验在壳层）。
    let mut sh_route: Option<String> = None;
    // ㊿+16轮：窗口尺寸（[shell] width/height）；两键同时合法才生效。
    let mut sh_width: Option<i32> = None;
    let mut sh_height: Option<i32> = None;
    // [parental] 段累积（Q9：段头在场即显式配置；缺键取终签默认值并 warning）。
    let mut pa_enabled: Option<bool> = None;
    let mut pa_limit: Option<u32> = None;
    let mut pa_weekend_start: Option<u16> = None;
    let mut pa_weekend_end: Option<u16> = None;
    for raw_line in source.lines() {
        let line = raw_line.trim();
        if is_section_header(line) {
            in_theme = line.eq_ignore_ascii_case("[theme]");
            in_network = line.eq_ignore_ascii_case("[network]");
            in_reader = line.eq_ignore_ascii_case("[book]");
            in_tts = line.eq_ignore_ascii_case("[tts]");
            in_leak_sentinel = line.eq_ignore_ascii_case("[leak_sentinel]");
            in_parental = line.eq_ignore_ascii_case("[parental]");
            in_shell = line.eq_ignore_ascii_case("[shell]");
            seen_reader |= in_reader;
            seen_tts |= in_tts;
            seen_leak_sentinel |= in_leak_sentinel;
            seen_parental |= in_parental;
            seen_shell |= in_shell;
            continue;
        }
        if !in_theme
            && !in_network
            && !in_reader
            && !in_tts
            && !in_leak_sentinel
            && !in_parental
            && !in_shell
        {
            continue;
        }
        let content = line.split('#').next().unwrap_or_default().trim();
        let Some((key, value)) = content.split_once('=') else {
            continue;
        };
        let key = key.trim();
        let value = value.trim();
        if in_network {
            if key.eq_ignore_ascii_case("server_url") {
                let unquoted = value.trim_matches(['"', '\'']).trim();
                config.server_url = (!unquoted.is_empty()).then(|| unquoted.to_string());
            } else if key.eq_ignore_ascii_case("bandwidth_limit_kbps") {
                // ⑳轮（Q-P27）：下载限速（kbps；0=不限速）；非法值 → 警告 + 按未配置处理（禁猜值）。
                config.download_bandwidth_limit_kbps = parse_u32_field(key, value, &mut warnings);
            }
            continue;
        }
        if in_reader {
            if key.eq_ignore_ascii_case("font_size") {
                rd_font = parse_f32_field(key, value, &mut warnings).or(rd_font);
            } else if key.eq_ignore_ascii_case("line_height") {
                rd_line = parse_f32_field(key, value, &mut warnings).or(rd_line);
            } else if key.eq_ignore_ascii_case("margin_ratio") {
                rd_margin = parse_f32_field(key, value, &mut warnings).or(rd_margin);
            } else if key.eq_ignore_ascii_case("theme") {
                let unquoted = value.trim_matches(['"', '\'']).trim();
                if unquoted.is_empty() {
                    warnings.push(format!("阅读主题 {value:?} 为空，[book] 段按未配置处理"));
                } else {
                    // 合法性（light/dark/sepia 闭集）在域 ReaderTheme::parse 单点裁决，
                    // core 不复制闭集（反硬编码：单一事实源）。
                    rd_theme = Some(unquoted.to_string());
                }
            }
            continue;
        }
        if in_tts {
            if key.eq_ignore_ascii_case("rate") {
                tts_rate = parse_f32_field(key, value, &mut warnings).or(tts_rate);
            } else if key.eq_ignore_ascii_case("volume") {
                tts_volume = parse_f32_field(key, value, &mut warnings).or(tts_volume);
            }
            continue;
        }
        if in_leak_sentinel {
            if key.eq_ignore_ascii_case("sample_interval_secs") {
                ls_sample = parse_u64_field(key, value, &mut warnings).or(ls_sample);
            } else if key.eq_ignore_ascii_case("window_secs") {
                ls_window = parse_u64_field(key, value, &mut warnings).or(ls_window);
            } else if key.eq_ignore_ascii_case("slope_limit_mib_per_hour") {
                ls_slope = parse_u64_field(key, value, &mut warnings).or(ls_slope);
            } else if key.eq_ignore_ascii_case("cooldown_secs") {
                ls_cooldown = parse_u64_field(key, value, &mut warnings).or(ls_cooldown);
            }
            continue;
        }
        if in_shell {
            if key.eq_ignore_ascii_case("width") || key.eq_ignore_ascii_case("height") {
                // ㊿+16轮（清单⑭「窗口 bounds 持久化」）：窗口尺寸**只持久化尺寸**，位置不持久化
                // （多屏/拔屏后位置可能越界 -> 位置持久化待屏幕范围校验落地）。
                // 两键**必须同时**合法才生效（单键缺失 -> 不记录），禁半截尺寸撑破布局。
                let parsed = value.trim().parse::<i32>().ok();
                if key.eq_ignore_ascii_case("width") {
                    sh_width = parsed;
                } else {
                    sh_height = parsed;
                }
            } else if key.eq_ignore_ascii_case("last_active_domain") {
                let unquoted = value.trim_matches(['"', '\'']).trim();
                if unquoted.is_empty() {
                    warnings.push(format!(
                        "壳层域记录 {value:?} 为空，[shell] 段按未记录处理（启动回落总览）"
                    ));
                } else {
                    // 词汇校验壳层单点（ui::pages::PAGES）：core 不复制页面表，
                    // 未知名恢复时由壳层回落总览（见 ui resolve_start_domain）。
                    sh_domain = Some(unquoted.to_string());
                }
            } else if key.eq_ignore_ascii_case("last_route") {
                let unquoted = value.trim_matches(['"', '\'']).trim();
                if unquoted.is_empty() {
                    warnings.push(format!(
                        "壳层路由记录 {value:?} 为空，[shell] 段按未记录处理（回域时落该域默认页）"
                    ));
                } else {
                    // 词汇校验壳层单点（域路由声明表）：core 不复制路由表，
                    // 未知名恢复时由壳层落该域默认页。
                    sh_route = Some(unquoted.to_string());
                }
            }
            continue;
        }
        if in_parental {
            if key.eq_ignore_ascii_case("enabled") {
                pa_enabled = parse_bool_field(key, value, &mut warnings).or(pa_enabled);
            } else if key.eq_ignore_ascii_case("daily_limit_minutes") {
                pa_limit = parse_u32_field(key, value, &mut warnings).or(pa_limit);
            } else if key.eq_ignore_ascii_case("weekend_start_minutes") {
                pa_weekend_start =
                    parse_minutes_field(key, value, &mut warnings).or(pa_weekend_start);
            } else if key.eq_ignore_ascii_case("weekend_end_minutes") {
                pa_weekend_end = parse_minutes_field(key, value, &mut warnings).or(pa_weekend_end);
            }
            continue;
        }
        if key.eq_ignore_ascii_case("mode") {
            let unquoted = value.trim_matches(['"', '\'']);
            if let Some(theme) = Theme::parse(unquoted) {
                config.appearance.theme = theme;
            } else {
                warnings.push(format!(
                    "未知主题 {unquoted:?}，已回退{}",
                    config.appearance.theme.label()
                ));
            }
        } else if key.eq_ignore_ascii_case("font_scale") {
            if let Some(scale) = FontScale::parse(value) {
                config.appearance.font_scale = scale;
            } else {
                warnings.push(format!(
                    "未知字号倍率 {value:?}，已回退{}",
                    config.appearance.font_scale.label()
                ));
            }
        }
    }
    config.reader = seen_reader
        .then(|| reader_prefs(rd_font, rd_line, rd_margin, rd_theme, &mut warnings))
        .flatten();
    // 段头缺席 = 未配置（None，静默；不是告警）；段头有而键不齐才 warning 丢弃。
    config.tts = seen_tts
        .then(|| tts_prefs(tts_rate, tts_volume, &mut warnings))
        .flatten();
    // [leak_sentinel]：缺席静默 None=哨兵不启动；有段头键不齐 → warning 丢弃
    // （同 [tts] 口径，但回落不是「域缺省哨兵」而是「哨兵不启用」）。
    config.leak_sentinel = seen_leak_sentinel
        .then(|| leak_sentinel_prefs(ls_sample, ls_window, ls_slope, ls_cooldown, &mut warnings))
        .flatten();
    // [parental]：段头缺席静默 None=未显式配置（app 回落 q9_policy）；段头在场
    // 即显式配置——缺键取终签默认值并 warning（透明披露，非静默兜底）。
    config.parental = seen_parental.then(|| {
        parental_prefs(
            pa_enabled,
            pa_limit,
            pa_weekend_start,
            pa_weekend_end,
            &mut warnings,
        )
    });
    // [shell]：段头缺席静默 None（未记录过，启动回落总览）；显式空值已按未记录
    // 处理并 warning（见 in_shell 分支）。
    let _ = seen_shell;
    config.last_active_domain = sh_domain;
    config.last_route = sh_route;
    // 窗口尺寸：两键**同时**存在且经 `normalized` 夹到合法区间才记录（半截/越界 -> 不记录）。
    config.window_size = match (sh_width, sh_height) {
        (Some(width), Some(height)) => crate::config::prefs::WindowSize::normalized(width, height),
        _ => None,
    };
    (config, warnings)
}

/// f32 键解析（非数字/空 → None + warning；NaN/inf 透传——钳制归域 normalize）。
pub fn parse_f32_field(key: &str, value: &str, warnings: &mut Vec<String>) -> Option<f32> {
    match value.trim().parse::<f32>() {
        Ok(parsed) => Some(parsed),
        Err(_) => {
            warnings.push(format!(
                "配置值 {value:?} 不是数字（{key}），[段] 按未配置处理"
            ));
            None
        }
    }
}

/// [book] 四键齐 → ReaderPrefs；缺键 → warning + None（app 回落域缺省）。
pub fn reader_prefs(
    font_size: Option<f32>,
    line_height: Option<f32>,
    margin_ratio: Option<f32>,
    theme: Option<String>,
    warnings: &mut Vec<String>,
) -> Option<ReaderPrefs> {
    match (font_size, line_height, margin_ratio, theme) {
        (Some(font_size), Some(line_height), Some(margin_ratio), Some(theme)) => {
            Some(ReaderPrefs {
                font_size,
                line_height,
                margin_ratio,
                theme,
            })
        }
        _ => {
            warnings.push(String::from(
                "[book] 阅读四旋钮配置不完整，已回退域缺省（font_size/line_height/margin_ratio/theme 需齐备）",
            ));
            None
        }
    }
}

/// [tts] 两键齐 → TtsPrefs；缺键 → warning + None（app 回落域缺省）。
pub fn tts_prefs(
    rate: Option<f32>,
    volume: Option<f32>,
    warnings: &mut Vec<String>,
) -> Option<TtsPrefs> {
    match (rate, volume) {
        (Some(rate), Some(volume)) => Some(TtsPrefs { rate, volume }),
        _ => {
            warnings.push(String::from(
                "[tts] 朗读两旋钮配置不完整，已回退域缺省（rate/volume 需齐备）",
            ));
            None
        }
    }
}

/// u64 键解析（非数字/空/负号 → None + warning；与 parse_f32_field 同口径）。
pub fn parse_u64_field(key: &str, value: &str, warnings: &mut Vec<String>) -> Option<u64> {
    match value.trim().parse::<u64>() {
        Ok(parsed) => Some(parsed),
        Err(_) => {
            warnings.push(format!(
                "配置值 {value:?} 不是非负整数（{key}），[段] 按未配置处理"
            ));
            None
        }
    }
}

/// bool 键解析（TOML 裸 true/false，大小写不敏感；引号包裹宽容剥离去重后判）。
/// 非布尔 → None + warning（不猜 "1"/"yes" 等别名——单一事实源口径）。
pub fn parse_bool_field(key: &str, value: &str, warnings: &mut Vec<String>) -> Option<bool> {
    match value
        .trim()
        .trim_matches(['"', '\''])
        .trim()
        .to_ascii_lowercase()
        .as_str()
    {
        "true" => Some(true),
        "false" => Some(false),
        _ => {
            warnings.push(format!(
                "配置值 {value:?} 不是布尔（true/false）（{key}），[段] 按未配置处理"
            ));
            None
        }
    }
}

/// u32 键解析（非数字/空/负号 → None + warning；同 parse_u64_field 口径）。
pub fn parse_u32_field(key: &str, value: &str, warnings: &mut Vec<String>) -> Option<u32> {
    match value.trim().parse::<u32>() {
        Ok(parsed) => Some(parsed),
        Err(_) => {
            warnings.push(format!(
                "配置值 {value:?} 不是非负整数（{key}），[段] 按未配置处理"
            ));
            None
        }
    }
}

/// 当日分钟数键解析（0..=1439；超出=结构性非法，同非数字口径 → None + warning）。
pub fn parse_minutes_field(key: &str, value: &str, warnings: &mut Vec<String>) -> Option<u16> {
    match value.trim().parse::<u16>() {
        Ok(parsed) if parsed <= 1439 => Some(parsed),
        _ => {
            warnings.push(format!(
                "配置值 {value:?} 不是当日分钟数（0..=1439）（{key}），[段] 按未配置处理"
            ));
            None
        }
    }
}

/// [parental] 四键 → ParentalPrefs。缺键取 `q9_policy()` 终签默认值并各记
/// 一条 warning（透明披露取过默认的键；区别于 leak_sentinel 的键不齐即丢弃——
/// Q9 有签署的初始策略基线，家长控制语义上必须始终有一份完整策略）。
pub fn parental_prefs(
    enabled: Option<bool>,
    daily_limit_minutes: Option<u32>,
    weekend_start_minutes: Option<u16>,
    weekend_end_minutes: Option<u16>,
    warnings: &mut Vec<String>,
) -> ParentalPrefs {
    let policy = ParentalPrefs::q9_policy();
    let mut defaulted: Vec<&str> = Vec::new();
    let enabled = enabled.or_else(|| {
        defaulted.push("enabled");
        Some(policy.enabled)
    });
    let daily_limit_minutes = daily_limit_minutes.or_else(|| {
        defaulted.push("daily_limit_minutes");
        Some(policy.daily_limit_minutes)
    });
    let weekend_start_minutes = weekend_start_minutes.or_else(|| {
        defaulted.push("weekend_start_minutes");
        Some(policy.weekend_start_minutes)
    });
    let weekend_end_minutes = weekend_end_minutes.or_else(|| {
        defaulted.push("weekend_end_minutes");
        Some(policy.weekend_end_minutes)
    });
    let (
        Some(enabled),
        Some(daily_limit_minutes),
        Some(weekend_start_minutes),
        Some(weekend_end_minutes),
    ) = (
        enabled,
        daily_limit_minutes,
        weekend_start_minutes,
        weekend_end_minutes,
    )
    else {
        // 理论不可达：上面 or_else 已全部填齐；留显式失败禁静默残缺策略。
        warnings.push(String::from(
            "[parental] 策略装配内部错误（缺键未按终签默认值填充）",
        ));
        return policy;
    };
    if !defaulted.is_empty() {
        warnings.push(format!(
            "[parental] 键 {} 缺省，已取 Q9 终签初始策略值（00 §B.1）",
            defaulted.join("/")
        ));
    }
    ParentalPrefs {
        enabled,
        daily_limit_minutes,
        weekend_start_minutes,
        weekend_end_minutes,
    }
}

/// [leak_sentinel] 四键齐 → LeakSentinelPrefs（哨兵启用）；缺键 → warning +
/// None（哨兵不启动——显式失败，不用 07 建议值静默兜底）。
pub fn leak_sentinel_prefs(
    sample_interval_secs: Option<u64>,
    window_secs: Option<u64>,
    slope_limit_mib_per_hour: Option<u64>,
    cooldown_secs: Option<u64>,
    warnings: &mut Vec<String>,
) -> Option<LeakSentinelPrefs> {
    match (
        sample_interval_secs,
        window_secs,
        slope_limit_mib_per_hour,
        cooldown_secs,
    ) {
        (
            Some(sample_interval_secs),
            Some(window_secs),
            Some(slope_limit_mib_per_hour),
            Some(cooldown_secs),
        ) => Some(LeakSentinelPrefs {
            sample_interval_secs,
            window_secs,
            slope_limit_mib_per_hour,
            cooldown_secs,
        }),
        _ => {
            warnings.push(String::from(
                "[leak_sentinel] 泄漏哨兵配置不完整，哨兵不启动（sample_interval_secs/window_secs/slope_limit_mib_per_hour/cooldown_secs 需齐备）",
            ));
            None
        }
    }
}

/// 仅替换本批拥有的两个键；未知行与 Section 均保留，重复自有键收敛为一个。
pub fn update_appearance(source: &str, appearance: Appearance) -> String {
    let mode_line = format!("mode = \"{}\"", appearance.theme.as_str());
    let scale_line = format!("font_scale = {}", appearance.font_scale.as_str());
    let mut output = Vec::new();
    let mut in_theme = false;
    let mut seen_theme = false;
    let mut wrote_mode = false;
    let mut wrote_scale = false;

    for raw_line in source.lines() {
        let trimmed = raw_line.trim();
        if is_section_header(trimmed) {
            if in_theme {
                append_missing(
                    &mut output,
                    wrote_mode,
                    wrote_scale,
                    &mode_line,
                    &scale_line,
                );
            }
            in_theme = trimmed.eq_ignore_ascii_case("[theme]");
            seen_theme |= in_theme;
            wrote_mode = false;
            wrote_scale = false;
            output.push(raw_line.to_string());
            continue;
        }
        if in_theme {
            let content = trimmed.split('#').next().unwrap_or_default().trim();
            if let Some((key, _)) = content.split_once('=') {
                if key.trim().eq_ignore_ascii_case("mode") {
                    if !wrote_mode {
                        output.push(mode_line.clone());
                        wrote_mode = true;
                    }
                    continue;
                }
                if key.trim().eq_ignore_ascii_case("font_scale") {
                    if !wrote_scale {
                        output.push(scale_line.clone());
                        wrote_scale = true;
                    }
                    continue;
                }
            }
        }
        output.push(raw_line.to_string());
    }
    if in_theme {
        append_missing(
            &mut output,
            wrote_mode,
            wrote_scale,
            &mode_line,
            &scale_line,
        );
    }
    if !seen_theme {
        if !output.is_empty() && !output.last().is_some_and(|line| line.is_empty()) {
            output.push(String::new());
        }
        output.push("[theme]".to_string());
        output.push(mode_line);
        output.push(scale_line);
    }
    let mut result = output.join("\n");
    result.push('\n');
    result
}

pub fn append_missing(
    output: &mut Vec<String>,
    wrote_mode: bool,
    wrote_scale: bool,
    mode_line: &str,
    scale_line: &str,
) {
    if !wrote_mode {
        output.push(mode_line.to_string());
    }
    if !wrote_scale {
        output.push(scale_line.to_string());
    }
}

/// ⑳轮（Q-P27）：`[network] bandwidth_limit_kbps` 重写（下载限速 kbps；0=不限速）。
///
/// 不变量与 `update_network` 同源：None=删除该键（去重收敛）；Some=原值行替换、
/// 缺键时插入到 `[network]` 段首键位；整节缺失且 Some=文末追加 `[network]` 节；
/// 其余行/节原文保留。**只动本键**（禁顺带改 `server_url`）。
pub fn update_bandwidth_limit(source: &str, kbps: Option<u32>) -> String {
    let key_line = kbps.map(|value| format!("bandwidth_limit_kbps = {value}"));
    let mut output = Vec::new();
    let mut in_network = false;
    let mut seen_network = false;
    let mut wrote_key = false;

    for raw_line in source.lines() {
        let trimmed = raw_line.trim();
        if is_section_header(trimmed) {
            if in_network && !wrote_key {
                if let Some(line) = &key_line {
                    output.push(line.clone());
                    wrote_key = true;
                }
            }
            in_network = trimmed.eq_ignore_ascii_case("[network]");
            seen_network |= in_network;
            output.push(raw_line.to_string());
            continue;
        }
        if in_network {
            let content = trimmed.split('#').next().unwrap_or_default().trim();
            if let Some((key, _)) = content.split_once('=') {
                if key.trim().eq_ignore_ascii_case("bandwidth_limit_kbps") {
                    if !wrote_key {
                        if let Some(line) = &key_line {
                            output.push(line.clone());
                            wrote_key = true;
                        }
                    }
                    continue;
                }
            }
        }
        output.push(raw_line.to_string());
    }
    if in_network && !wrote_key {
        if let Some(line) = &key_line {
            output.push(line.clone());
        }
    }
    if !seen_network {
        if let Some(line) = key_line {
            if !output.is_empty() && !output.last().is_some_and(|last| last.is_empty()) {
                output.push(String::new());
            }
            output.push("[network]".to_string());
            output.push(line);
        }
    }
    let mut result = output.join("\n");
    result.push('\n');
    result
}

/// `[network] server_url` 重写：None=删除该键（去重收敛）；Some=原值行替换、
/// 缺键时插入到 `[network]` 段首键位；整节缺失且 Some=文末追加 `[network]` 节。
/// 其余行/节原文保留（与 update_appearance 同一不变量）。
pub fn update_network(source: &str, server_url: Option<&str>) -> String {
    let key_line = server_url.map(|url| format!("server_url = \"{url}\""));
    let mut output = Vec::new();
    let mut in_network = false;
    let mut seen_network = false;
    let mut wrote_key = false;

    for raw_line in source.lines() {
        let trimmed = raw_line.trim();
        if is_section_header(trimmed) {
            if in_network && !wrote_key {
                if let Some(line) = &key_line {
                    output.push(line.clone());
                    wrote_key = true;
                }
            }
            in_network = trimmed.eq_ignore_ascii_case("[network]");
            seen_network |= in_network;
            // wrote_key 不随节重置：重复 [network] 节（非法但宽容）时键仍收敛为一次。
            output.push(raw_line.to_string());
            continue;
        }
        if in_network {
            let content = trimmed.split('#').next().unwrap_or_default().trim();
            if let Some((key, _)) = content.split_once('=') {
                if key.trim().eq_ignore_ascii_case("server_url") {
                    if !wrote_key {
                        if let Some(line) = &key_line {
                            output.push(line.clone());
                            wrote_key = true;
                        }
                    }
                    continue;
                }
            }
        }
        output.push(raw_line.to_string());
    }
    if in_network && !wrote_key {
        if let Some(line) = &key_line {
            output.push(line.clone());
        }
    }
    if !seen_network {
        if let Some(line) = key_line {
            if !output.is_empty() && !output.last().is_some_and(|last| last.is_empty()) {
                output.push(String::new());
            }
            output.push("[network]".to_string());
            output.push(line);
        }
    }
    let mut result = output.join("\n");
    result.push('\n');
    result
}

pub fn is_section_header(line: &str) -> bool {
    line.starts_with('[') && line.ends_with(']')
}

/// 泛化键级重写：目标 Section 的键集合（键名 + 完整值行，值行格式由调用方定）。
/// 不变量与 update_appearance/update_network 同源：
/// - 段内已有键：首次出现替换为新行，后续重复行删除（键收敛为一次）；
/// - 段内缺键：追加到段尾（节切换/EOF 处），不插到段首——与既有 save 语义一致；
/// - 整节缺失：文末追加空行分隔 + 段头 + 全部键行；
/// - 其余行/节（含注释、未知键）原文保留；重复目标节（非法但宽容）键仍收敛为一次。
///
/// 删除目标 Section 的指定键（㊿+17轮 · 补上轮登记的**清除语义**缺口）。
///
/// 不变量与 `update_section` 同源：段内命中键 → **整行删除**（含该行注释一并丢弃，禁留孤儿注释）；
/// 段内缺键 / 整节缺失 → **不动文件**（禁凭空造节）；其余行/节（含注释、未知键）**原文保留**。
pub fn remove_section_keys(source: &str, section: &str, keys: &[&str]) -> String {
    let header = format!("[{section}]");
    let mut output = Vec::new();
    let mut in_section = false;
    for raw_line in source.lines() {
        let trimmed = raw_line.trim();
        if is_section_header(trimmed) {
            in_section = trimmed.eq_ignore_ascii_case(&header);
            output.push(raw_line.to_string());
            continue;
        }
        if in_section {
            let content = trimmed.split('#').next().unwrap_or_default().trim();
            if let Some((key, _)) = content.split_once('=') {
                if keys
                    .iter()
                    .any(|name| name.eq_ignore_ascii_case(key.trim()))
                {
                    continue;
                }
            }
        }
        output.push(raw_line.to_string());
    }
    let mut result = output.join("\n");
    result.push('\n');
    result
}

pub fn update_section(source: &str, section: &str, keys: &[(&str, String)]) -> String {
    let header = format!("[{section}]");
    let mut output = Vec::new();
    let mut in_section = false;
    let mut seen_section = false;
    // wrote 不随节重置：重复 [section] 节时键仍只写一次（同 update_network）。
    let mut wrote = vec![false; keys.len()];

    for raw_line in source.lines() {
        let trimmed = raw_line.trim();
        if is_section_header(trimmed) {
            if in_section {
                append_missing_section_keys(&mut output, &mut wrote, keys);
            }
            in_section = trimmed.eq_ignore_ascii_case(&header);
            seen_section |= in_section;
            output.push(raw_line.to_string());
            continue;
        }
        if in_section {
            let content = trimmed.split('#').next().unwrap_or_default().trim();
            if let Some((key, _)) = content.split_once('=') {
                if let Some(index) = keys
                    .iter()
                    .position(|(name, _)| name.eq_ignore_ascii_case(key.trim()))
                {
                    if !wrote[index] {
                        output.push(keys[index].1.clone());
                        wrote[index] = true;
                    }
                    continue;
                }
            }
        }
        output.push(raw_line.to_string());
    }
    if in_section {
        append_missing_section_keys(&mut output, &mut wrote, keys);
    }
    if !seen_section {
        if !output.is_empty() && !output.last().is_some_and(|line| line.is_empty()) {
            output.push(String::new());
        }
        output.push(header);
        for (_, line) in keys {
            output.push(line.clone());
        }
    }
    let mut result = output.join("\n");
    result.push('\n');
    result
}

pub fn append_missing_section_keys(
    output: &mut Vec<String>,
    wrote: &mut [bool],
    keys: &[(&str, String)],
) {
    for (index, (_, line)) in keys.iter().enumerate() {
        if !wrote[index] {
            output.push(line.clone());
            wrote[index] = true;
        }
    }
}

pub fn recover_interrupted_swap(path: &Path) -> Result<(), ConfigError> {
    let backup = backup_path(path);
    if !path.exists() && backup.exists() {
        fs::rename(&backup, path).map_err(|error| ConfigError::io("恢复备份配置", path, error))?;
    }
    Ok(())
}

pub fn write_recoverable(path: &Path, contents: &[u8]) -> Result<(), ConfigError> {
    let parent = path
        .parent()
        .ok_or_else(|| ConfigError::InvalidPath(path.to_path_buf()))?;
    fs::create_dir_all(parent).map_err(|error| ConfigError::io("创建配置目录", parent, error))?;

    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or_default();
    let temporary = path.with_extension(format!("toml.{}-{nanos}.tmp", std::process::id()));
    let write_result = (|| -> Result<(), ConfigError> {
        let mut file = fs::File::create(&temporary)
            .map_err(|error| ConfigError::io("创建临时配置", &temporary, error))?;
        io::Write::write_all(&mut file, contents)
            .map_err(|error| ConfigError::io("写入临时配置", &temporary, error))?;
        file.sync_all()
            .map_err(|error| ConfigError::io("同步临时配置", &temporary, error))?;
        Ok(())
    })();
    if let Err(error) = write_result {
        let _ = fs::remove_file(&temporary);
        return Err(error);
    }

    let backup = backup_path(path);
    if backup.exists() {
        fs::remove_file(&backup)
            .map_err(|error| ConfigError::io("清理旧配置备份", &backup, error))?;
    }
    if path.exists() {
        fs::rename(path, &backup).map_err(|error| ConfigError::io("备份现有配置", path, error))?;
    }
    if let Err(error) = fs::rename(&temporary, path) {
        if backup.exists() {
            let _ = fs::rename(&backup, path);
        }
        let _ = fs::remove_file(&temporary);
        return Err(ConfigError::io("替换配置文件", path, error));
    }
    if backup.exists() {
        fs::remove_file(&backup)
            .map_err(|error| ConfigError::io("清理配置备份", &backup, error))?;
    }
    Ok(())
}

pub fn backup_path(path: &Path) -> PathBuf {
    path.with_extension("toml.bak")
}

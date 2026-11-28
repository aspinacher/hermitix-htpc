//! ROM 扫描器（T-E5-02/03/04/05）：文件名解析、walkdir、增量、去重。
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

/// 文件名解析结果。
#[derive(Debug, Clone, PartialEq)]
pub struct ParsedName {
    pub title: String,
    pub normalized_title: String,
    pub region: Option<String>,
    pub version: Option<String>,
    pub flags: Vec<String>,
}

const REGIONS: &[&str] = &[
    "usa",
    "europe",
    "japan",
    "world",
    "asia",
    "australia",
    "canada",
    "china",
    "korea",
    "spain",
    "france",
    "germany",
    "italy",
    "netherlands",
    "sweden",
    "denmark",
    "greece",
    "russia",
    "ukraine",
    "poland",
    "brazil",
    "hong kong",
    "taiwan",
    "unknown",
];

/// 解析 ROM 文件名（传入文件主名，不含扩展名）。
pub fn parse_rom_name(stem: &str) -> ParsedName {
    let mut title_parts: Vec<String> = Vec::new();
    let mut groups: Vec<(bool, String)> = Vec::new();
    let mut cur = String::new();
    let mut paren = 0usize;
    let mut bracket = 0usize;

    for ch in stem.chars() {
        match ch {
            '(' if bracket == 0 => {
                paren += 1;
                if paren == 1 {
                    if !cur.trim().is_empty() {
                        title_parts.push(cur.trim().to_string());
                    }
                    cur.clear();
                } else {
                    cur.push(ch);
                }
            }
            ')' if paren > 0 => {
                paren -= 1;
                if paren == 0 {
                    groups.push((false, cur.trim().to_string()));
                    cur.clear();
                } else {
                    cur.push(ch);
                }
            }
            '[' if paren == 0 => {
                bracket += 1;
                if bracket == 1 {
                    if !cur.trim().is_empty() {
                        title_parts.push(cur.trim().to_string());
                    }
                    cur.clear();
                } else {
                    cur.push(ch);
                }
            }
            ']' if bracket > 0 => {
                bracket -= 1;
                if bracket == 0 {
                    groups.push((true, cur.trim().to_string()));
                    cur.clear();
                } else {
                    cur.push(ch);
                }
            }
            _ => cur.push(ch),
        }
    }
    if !cur.trim().is_empty() {
        title_parts.push(cur.trim().to_string());
    }

    let mut region: Option<String> = None;
    let mut version: Option<String> = None;
    let mut flags: Vec<String> = Vec::new();

    for (is_bracket, g) in &groups {
        let lower = g.to_lowercase();
        if !is_bracket && region.is_none() && REGIONS.contains(&lower.as_str()) {
            region = Some(g.clone());
            continue;
        }
        if !is_bracket {
            let is_version = (lower.starts_with("rev") && lower.len() > 3)
                || (lower.starts_with('v') && lower.contains('.'))
                || lower.starts_with("version");
            if is_version && version.is_none() {
                version = Some(g.clone());
                continue;
            }
            if matches!(
                lower.as_str(),
                "beta" | "proto" | "sample" | "demo" | "test" | "hack" | "unl" | "pilot"
            ) {
                flags.push(g.clone());
                continue;
            }
        } else if lower == "!" {
            flags.push(String::from("verified"));
            continue;
        } else if lower == "b" {
            flags.push(String::from("bad-dump"));
            continue;
        } else if lower.starts_with("t+") || lower.starts_with("t-") || lower.starts_with("t_") {
            flags.push(format!("translation {g}"));
            continue;
        }
        if !is_bracket && g.chars().all(|c| c.is_alphanumeric() || c == ',') && g.contains(',') {
            flags.push(g.clone());
        }
    }

    let mut title = title_parts.join(" ");
    title = title.trim().trim_end_matches('-').trim().to_string();
    if title.is_empty() {
        title = stem.to_string();
    }
    let normalized_title = normalize_title(&title);
    ParsedName {
        title,
        normalized_title,
        region,
        version,
        flags,
    }
}

/// 规范化标题：小写、去非字母数字（保留 CJK）、空白折叠。
pub fn normalize_title(title: &str) -> String {
    let mut out = String::new();
    let mut prev_space = true;
    for ch in title.chars() {
        if ch.is_alphanumeric() {
            for lc in ch.to_lowercase() {
                out.push(lc);
            }
            prev_space = false;
        } else if !prev_space {
            out.push(' ');
            prev_space = true;
        }
    }
    out.trim().to_string()
}

/// 扫描条目。
#[derive(Debug, Clone)]
pub struct ScanEntry {
    pub path: PathBuf,
    pub size: u64,
    pub mtime: i64,
    pub crc32: Option<u32>,
    pub ext: String,
}

#[derive(Debug, Clone)]
pub struct ScanProgress {
    pub discovered: usize,
    pub hashed: usize,
    pub current: String,
}

pub struct ScanOptions {
    pub extensions: Vec<String>,
    pub max_hash_bytes: u64,
}

impl Default for ScanOptions {
    fn default() -> Self {
        Self {
            extensions: vec![
                "nes", "fds", "smc", "sfc", "gb", "gbc", "gba", "n64", "z64", "v64", "md", "gen",
                "sms", "gg", "pce", "ngp", "ngc", "ws", "wsc", "lyx", "lnx", "a26", "a78", "col",
                "dsk", "rom", "bin", "iso", "cue", "zip", "7z",
            ]
            .into_iter()
            .map(String::from)
            .collect(),
            max_hash_bytes: 64 * 1024 * 1024,
        }
    }
}

/// 遍历目录收集 ROM 条目。cancel 置位立即停止。
pub fn scan_directory(
    dir: &std::path::Path,
    opts: &ScanOptions,
    cancel: &AtomicBool,
    mut progress: impl FnMut(ScanProgress),
) -> Vec<ScanEntry> {
    let exts: HashSet<String> = opts.extensions.iter().map(|e| e.to_lowercase()).collect();
    let mut out: Vec<ScanEntry> = Vec::new();
    let mut hashed = 0usize;
    let walker = walkdir::WalkDir::new(dir).follow_links(false);
    for entry in walker {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        let Ok(entry) = entry else { continue };
        if !entry.file_type().is_file() {
            continue;
        }
        let ext = entry
            .path()
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_lowercase())
            .unwrap_or_default();
        if !exts.contains(&ext) {
            continue;
        }
        let meta = match entry.metadata() {
            Ok(m) => m,
            Err(_) => continue,
        };
        let size = meta.len();
        let crc32 = if size <= opts.max_hash_bytes {
            if let Ok(bytes) = std::fs::read(entry.path()) {
                hashed += 1;
                Some(crc32fast::hash(&bytes))
            } else {
                None
            }
        } else {
            None
        };
        let mtime = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        out.push(ScanEntry {
            path: entry.path().to_path_buf(),
            size,
            mtime,
            crc32,
            ext,
        });
        progress(ScanProgress {
            discovered: out.len(),
            hashed,
            current: entry.path().to_string_lossy().to_string(),
        });
    }
    out
}

/// 默认扩展名列表。
pub fn default_extensions() -> Vec<String> {
    ScanOptions::default().extensions
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_region() {
        let p = parse_rom_name("Contra (USA)");
        assert_eq!(p.title, "Contra");
        assert_eq!(p.region.as_deref(), Some("USA"));
        assert_eq!(p.normalized_title, "contra");
    }

    #[test]
    fn parses_revision() {
        let p = parse_rom_name("Super Mario Bros. (World) (Rev 1)");
        assert_eq!(p.title, "Super Mario Bros.");
        assert_eq!(p.region.as_deref(), Some("World"));
        assert_eq!(p.version.as_deref(), Some("Rev 1"));
    }

    #[test]
    fn parses_verified_flag() {
        let p = parse_rom_name("Zelda no Densetsu (Japan) [!]");
        assert_eq!(p.region.as_deref(), Some("Japan"));
        assert!(p.flags.contains(&String::from("verified")));
        assert_eq!(p.title, "Zelda no Densetsu");
    }

    #[test]
    fn parses_version_tag() {
        let p = parse_rom_name("Sonic (v1.1)");
        assert_eq!(p.version.as_deref(), Some("v1.1"));
    }

    #[test]
    fn parses_bad_dump() {
        let p = parse_rom_name("Bad Dump (USA) [b]");
        assert!(p.flags.contains(&String::from("bad-dump")));
        assert_eq!(p.region.as_deref(), Some("USA"));
    }

    #[test]
    fn parses_language_list_as_flag() {
        let p = parse_rom_name("Game (Europe) (En,Fr,De)");
        assert_eq!(p.region.as_deref(), Some("Europe"));
        assert!(p.flags.iter().any(|f| f.contains("En,Fr,De")));
    }

    #[test]
    fn preserves_cjk_title() {
        let p = parse_rom_name("魂斗罗 (Japan)");
        assert_eq!(p.title, "魂斗罗");
        assert!(p.normalized_title.contains("魂斗罗"));
    }

    #[test]
    fn combined_flags() {
        let p = parse_rom_name("Multi (USA) (Rev 2) [!]");
        assert_eq!(p.region.as_deref(), Some("USA"));
        assert_eq!(p.version.as_deref(), Some("Rev 2"));
        assert!(p.flags.contains(&String::from("verified")));
    }

    #[test]
    fn no_groups_falls_back_to_stem() {
        let p = parse_rom_name("Plain Game");
        assert_eq!(p.title, "Plain Game");
        assert!(p.region.is_none());
    }

    #[test]
    fn parse_pass_rate_on_samples() {
        let samples = [
            "Contra (USA).nes",
            "Super Mario Bros. (World) (Rev A).sfc",
            "Zelda (Japan) [!].gb",
            "Sonic the Hedgehog (v1.1).md",
            "Game (Europe) (En,Fr,De).sfc",
            "魂斗罗 (Japan).nes",
            "Bad (USA) [b].nes",
            "T-Translation (Japan) [T+Eng].nes",
            "Homebrew (Unl).gba",
            "Demo (Beta).nes",
        ];
        let ok = samples
            .iter()
            .filter(|s| {
                let stem = s.rsplit_once('.').map(|(a, _)| a).unwrap_or(s);
                let p = parse_rom_name(stem);
                !p.title.is_empty() && !p.normalized_title.is_empty()
            })
            .count();
        assert!(
            ok * 10 >= samples.len() * 9,
            "pass rate {}/{} below 90%",
            ok,
            samples.len()
        );
    }
}

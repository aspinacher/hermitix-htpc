//! ROM 扫描器（T-E5-02/03/04/05）：文件名解析、walkdir、增量、去重。
use std::collections::HashSet;
use std::io::Read;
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

/// 流式 crc32 分块尺寸（P1-3：禁整读，堆峰值=单块；与 net `RAW_STREAM_CHUNK_BYTES`
/// 同值不同源——域级常量不跨 crate 引，避免 scanner 依赖 net）。
const HASH_CHUNK_BYTES: usize = 64 * 1024;

/// 流式 crc32（P1-3）：分块读入 Hasher，禁整读进堆（旧 `fs::read` 对 ≤64MB
/// 文件峰值=全尺寸）。任一块读失败即整体失败返 None（调用方不计入 hashed
/// ——同旧 `fs::read` 原子失败语义；`ErrorKind::Interrupted` 按 std 惯例重试，
/// `fs::read` 内部同样重试，语义对齐）。空文件 → Some(0)（同旧口径）。
fn hash_file_streaming(path: &std::path::Path) -> Option<u32> {
    let mut file = std::fs::File::open(path).ok()?;
    let mut hasher = crc32fast::Hasher::new();
    let mut buf = vec![0u8; HASH_CHUNK_BYTES];
    loop {
        match file.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => hasher.update(&buf[..n]),
            Err(ref e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => return None,
        }
    }
    Some(hasher.finalize())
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
            // P1-3 流式 Hasher：分块读入，禁整读（失败 None 不计 hashed，同旧语义）。
            if let Some(hash) = hash_file_streaming(entry.path()) {
                hashed += 1;
                Some(hash)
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

    /// P1-3 流式 crc32 fixture（R8：政策临时目录）。
    fn hash_fixture(name: &str, bytes: &[u8]) -> (tempfile::TempDir, std::path::PathBuf) {
        let dir = tempfile::tempdir_in(hermitix_core::tmp::unique("lobby-hash-fixture"))
            .expect("tempdir in policy dir");
        let path = dir.path().join(name);
        std::fs::write(&path, bytes).expect("write fixture");
        (dir, path)
    }

    /// 流式 Hasher 跨块等价：200KB（>3×64KB 块）与整读基线同哈希；
    /// 「整读基线」只在测试 fixture 上做（fixture 有界），生产路径禁整读。
    #[test]
    fn hash_file_streaming_matches_whole_read() {
        let bytes: Vec<u8> = (0..200_000u32).map(|i| (i % 251) as u8).collect();
        let (_dir, path) = hash_fixture("big.nes", &bytes);
        let expected = crc32fast::hash(&bytes);
        assert_eq!(hash_file_streaming(&path), Some(expected));
    }

    /// 块边界对齐：恰为 1 块（64KB）与恰为 2 块（128KB）——末块读返回 0 的
    /// 收尾路径与中间块同序，防 off-by-one 丢尾块/多读空块。
    #[test]
    fn hash_file_streaming_chunk_boundaries() {
        for size in [HASH_CHUNK_BYTES, HASH_CHUNK_BYTES * 2, HASH_CHUNK_BYTES + 1] {
            let bytes: Vec<u8> = (0..size).map(|i| (i % 7) as u8).collect();
            let (_dir, path) = hash_fixture("aligned.nes", &bytes);
            assert_eq!(
                hash_file_streaming(&path),
                Some(crc32fast::hash(&bytes)),
                "size {size} 跨块哈希应等于整读基线"
            );
        }
    }

    /// 空文件 → Some(0)（同旧 fs::read 空 Vec 口径）；缺失文件 → None
    /// （不计入 hashed，旧原子失败语义）。
    #[test]
    fn hash_file_streaming_empty_and_missing() {
        let (dir, empty) = hash_fixture("empty.nes", b"");
        assert_eq!(hash_file_streaming(&empty), Some(0));
        assert_eq!(hash_file_streaming(&dir.path().join("ghost.nes")), None);
    }

    /// scan 端到端：小文件出 crc32（正确值）；超 max_hash_bytes 体积门槛的
    /// 文件 crc32=None 且不计 hashed（门槛语义保持，不为测大文件真造 64MB）。
    #[test]
    fn scan_directory_hashes_small_and_gates_oversize() {
        let dir = tempfile::tempdir_in(hermitix_core::tmp::unique("lobby-scan-fixture"))
            .expect("tempdir in policy dir");
        let small = b"PK\x03\x04tiny-rom".to_vec();
        let large: Vec<u8> = (0..64u32).map(|i| i as u8).collect();
        std::fs::write(dir.path().join("small.nes"), &small).expect("write small");
        std::fs::write(dir.path().join("large.nes"), &large).expect("write large");
        let opts = ScanOptions {
            max_hash_bytes: 32, // 门槛压到 32B：small(12B)过、large(64B)拦
            ..Default::default()
        };
        let cancel = AtomicBool::new(false);
        let mut last = ScanProgress {
            discovered: 0,
            hashed: 0,
            current: String::new(),
        };
        let entries = scan_directory(dir.path(), &opts, &cancel, |p| last = p);
        assert_eq!(last.discovered, 2);
        assert_eq!(last.hashed, 1, "仅一个文件过体积门槛");
        let small_entry = entries
            .iter()
            .find(|e| {
                e.path.extension().and_then(|x| x.to_str()) == Some("nes")
                    && e.size as usize == small.len()
            })
            .expect("small.nes 应入列");
        assert_eq!(small_entry.crc32, Some(crc32fast::hash(&small)));
        let large_entry = entries
            .iter()
            .find(|e| e.size as usize == large.len())
            .expect("large.nes 应入列");
        assert_eq!(large_entry.crc32, None, "超门槛文件不哈希");
    }
}

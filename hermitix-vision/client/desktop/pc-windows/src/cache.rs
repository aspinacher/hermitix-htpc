//! 缩略图磁盘缓存（VC-2）：%LOCALAPPDATA%/hermitix-vision/thumbs/<photo_id>.bin
//! 命中即不出网（NFR-1：二次浏览缩略图不出网）。

use std::path::PathBuf;

fn thumb_dir() -> PathBuf {
    let base = match std::env::var("LOCALAPPDATA") {
        Ok(d) => PathBuf::from(d),
        Err(_) => std::env::current_exe()
            .ok()
            .and_then(|e| e.parent().map(|p| p.to_path_buf()))
            .unwrap_or_else(|| PathBuf::from(".")),
    };
    let dir = base.join("hermitix-vision-thumbs");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

/// 缓存总量上限（字节）：超出按 mtime 淘汰最旧文件（启动时执行一次）。
pub fn enforce_cap(max_bytes: u64) {
    let dir = thumb_dir();
    let mut entries: Vec<(std::path::PathBuf, u64, std::time::SystemTime)> = Vec::new();
    let mut total: u64 = 0;
    if let Ok(rd) = std::fs::read_dir(&dir) {
        for e in rd.flatten() {
            let p = e.path();
            if p.extension().and_then(|x| x.to_str()) != Some("bin") {
                continue;
            }
            let meta = match e.metadata() {
                Ok(m) => m,
                Err(_) => continue,
            };
            let size = meta.len();
            let mtime = meta.modified().unwrap_or(std::time::SystemTime::UNIX_EPOCH);
            total += size;
            entries.push((p, size, mtime));
        }
    }
    if total <= max_bytes {
        return;
    }
    entries.sort_by_key(|(_, _, m)| *m);
    for (p, size, _) in entries {
        if total <= max_bytes {
            break;
        }
        if std::fs::remove_file(&p).is_ok() {
            total = total.saturating_sub(size);
        }
    }
}

/// 孤儿清理：仅保留 id 集内的缩略图；返回清理数（库加载后调用）。
pub fn retain_only(ids: &std::collections::HashSet<String>) -> usize {
    let dir = thumb_dir();
    let mut removed = 0usize;
    if let Ok(rd) = std::fs::read_dir(&dir) {
        for e in rd.flatten() {
            let p = e.path();
            if p.extension().and_then(|x| x.to_str()) != Some("bin") {
                continue;
            }
            let stem = p.file_stem().and_then(|x| x.to_str()).unwrap_or("").to_string();
            // 自审：质量后缀键（id:f / id:t）剥离后比对——否则后缀键被误判孤儿清理
            let base = stem
                .strip_suffix(":f")
                .or_else(|| stem.strip_suffix(":t"))
                .unwrap_or(&stem);
            if !ids.contains(base) {
                if std::fs::remove_file(&p).is_ok() {
                    removed += 1;
                }
            }
        }
    }
    removed
}

pub fn get(photo_id: &str) -> Option<Vec<u8>> {
    std::fs::read(thumb_dir().join(format!("{}.bin", photo_id))).ok()
}

pub fn put(photo_id: &str, bytes: &[u8]) {
    let _ = std::fs::write(thumb_dir().join(format!("{}.bin", photo_id)), bytes);
}

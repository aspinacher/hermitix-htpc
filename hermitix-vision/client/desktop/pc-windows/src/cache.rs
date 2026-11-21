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

pub fn get(photo_id: &str) -> Option<Vec<u8>> {
    std::fs::read(thumb_dir().join(format!("{}.bin", photo_id))).ok()
}

pub fn put(photo_id: &str, bytes: &[u8]) {
    let _ = std::fs::write(thumb_dir().join(format!("{}.bin", photo_id)), bytes);
}

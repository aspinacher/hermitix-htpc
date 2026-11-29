//! Steam Grid 封面（零 API key）：CDN 直拼 + 本地磁盘缓存。
//!
//! URL 规则（Steam 公开静态资源，无需 key）：
//!   https://cdn.cloudflare.steamstatic.com/steam/apps/{appid}/library_600x900.jpg
//! 下载失败/占位空图时返回 None，调用方回落文字卡片（离线可用）。
//!
//! B1 收敛备注：下载传输原为 reqwest::blocking；拍平后暂走 std 垫片
//! （见 `crate::steam::transport`，仅 http:// 明文），https:// CDN 真实拉取
//! 待 Wave 2 hermitix-net 落地后切换，失败回落语义不变（返回 None）。

use crate::steam::transport;
use std::path::{Path, PathBuf};

/// 竖向 library 封面 URL（600x900，网格卡片比例）。
pub fn cover_url(appid: &str) -> String {
    format!("https://cdn.cloudflare.steamstatic.com/steam/apps/{appid}/library_600x900.jpg")
}

/// appid 白名单校验：仅 ASCII 字母数字。
/// Steam appid 为数字串（owned 面为 u64 数字串；本机扫描面来自本地 VDF 文件=
/// 用户可控输入）。
///
/// 修因（lobby 打磨轮 D16）：appid 直接 `format!("{appid}.jpg")` join 缓存目录时，
/// 含 `/`/`\`/`..` 的值可穿越缓存目录写到任意路径（VDF 可控面）；以路径组件白名单
/// 封闭该面。非白名单 → None（封面回落文字卡片，无害降级）。
fn safe_appid(appid: &str) -> Option<&str> {
    if !appid.is_empty() && appid.chars().all(|c| c.is_ascii_alphanumeric()) {
        Some(appid)
    } else {
        None
    }
}

/// 缓存文件路径（{appid}.jpg）。非法 appid → None（D16）。
pub fn cache_path(cache_dir: &Path, appid: &str) -> Option<PathBuf> {
    safe_appid(appid).map(|a| cache_dir.join(format!("{a}.jpg")))
}

/// 缓存根目录（随客户端数据目录）。
pub fn covers_dir(base_data_dir: &Path) -> PathBuf {
    base_data_dir.join("covers")
}

/// 核心逻辑（URL 可注入，便于测试）：已缓存直接复用，否则下载落盘。
/// 约束：HTTP 200 且 body ≥ 1KB（过滤 Steam 占位空图）。
pub fn ensure_cached_from(url: &str, appid: &str, cache_dir: &Path) -> Option<PathBuf> {
    let appid = safe_appid(appid)?;
    let path = cache_dir.join(format!("{appid}.jpg"));
    if path.exists() {
        return Some(path);
    }
    let (status, bytes) = transport::http_get(url, std::time::Duration::from_secs(8)).ok()?;
    if !(200..300).contains(&status) {
        return None;
    }
    if bytes.len() < 1024 {
        return None; // 占位空图
    }
    std::fs::create_dir_all(cache_dir).ok()?;
    // 原子落盘（D16 同族）：先写唯一后缀 tmp 再 rename，崩溃/并发不留半截缓存。
    // Windows rename 覆盖已存在目标；正常路径 path.exists() 已提前返回、不冲突。
    let tmp = cache_dir.join(format!("{appid}.{}.tmp", std::process::id()));
    std::fs::write(&tmp, &bytes).ok()?;
    std::fs::rename(&tmp, &path).ok()?;
    Some(path)
}

/// CDN 封面（URL 固定规则）。
pub fn ensure_cached(appid: &str, cache_dir: &Path) -> Option<PathBuf> {
    ensure_cached_from(&cover_url(appid), appid, cache_dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn url_rule_matches_steam_cdn() {
        assert_eq!(
            cover_url("620"),
            "https://cdn.cloudflare.steamstatic.com/steam/apps/620/library_600x900.jpg"
        );
    }

    #[test]
    fn cache_path_naming() {
        let dir = hermitix_core::tmp::dir().join("hermit-covers-test");
        assert_eq!(
            cache_path(&dir, "730").expect("numeric appid"),
            dir.join("730.jpg")
        );
    }

    #[test]
    fn covers_dir_appends_covers() {
        let base = std::path::Path::new("/data/hermitix-lobby");
        assert_eq!(
            covers_dir(base),
            std::path::Path::new("/data/hermitix-lobby/covers")
        );
    }

    #[test]
    fn downloads_from_local_server_and_caches() {
        // 本地假服务端返回"有效"封面（≥1KB）
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut s = match stream {
                    Ok(s) => s,
                    Err(_) => break,
                };
                let mut buf = [0u8; 256];
                let _ = std::io::Read::read(&mut s, &mut buf);
                let body = vec![0xFFu8; 4096]; // 假 JPEG 字节
                let resp = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", body.len());
                let _ = std::io::Write::write_all(&mut s, resp.as_bytes());
                let _ = std::io::Write::write_all(&mut s, &body);
            }
        });
        let dir =
            hermitix_core::tmp::dir().join(format!("hermit-covers-dl-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let url = format!("http://127.0.0.1:{port}/cover.jpg");
        let p1 = ensure_cached_from(&url, "620", &dir).expect("应下载");
        assert!(p1.exists());
        assert_eq!(std::fs::metadata(&p1).unwrap().len(), 4096);
        // 二次调用命中缓存（服务端已关闭请求数不计）
        let p2 = ensure_cached_from(&url, "620", &dir).expect("应命中缓存");
        assert_eq!(p1, p2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn tiny_body_rejected() {
        // 占位空图（<1KB）→ None
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut s = match stream {
                    Ok(s) => s,
                    Err(_) => break,
                };
                let mut buf = [0u8; 64];
                let _ = std::io::Read::read(&mut s, &mut buf);
                let _ = std::io::Write::write_all(
                    &mut s,
                    b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\nabc",
                );
            }
        });
        let dir =
            hermitix_core::tmp::dir().join(format!("hermit-covers-tiny-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let url = format!("http://127.0.0.1:{port}/c.jpg");
        assert!(
            ensure_cached_from(&url, "730", &dir).is_none(),
            "小 body 应拒绝"
        );
        assert!(
            !cache_path(&dir, "730").expect("numeric appid").exists(),
            "不应留缓存文件"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rejects_path_traversal_appid() {
        // D16 回归：本地 VDF 可控 appid 含路径分隔符/穿越段/空白一律拒收，
        // 不得在缓存目录外落盘（旧实现直接 join 可写任意路径）。
        let dir = hermitix_core::tmp::dir().join("hermit-covers-trav");
        for bad in ["../../evil", "a/b", "..\\x", "", "620 ok", "..", "."] {
            assert!(
                cache_path(&dir, bad).is_none(),
                "path traversal appid must be rejected: {bad}"
            );
            assert!(
                ensure_cached_from("http://127.0.0.1:1/none.jpg", bad, &dir).is_none(),
                "ensure 侧同样拒收: {bad}"
            );
        }
        assert!(cache_path(&dir, "620").is_some());
    }

    #[test]
    fn unreachable_url_returns_none() {
        let dir =
            hermitix_core::tmp::dir().join(format!("hermit-covers-unreach-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert!(ensure_cached_from("http://127.0.0.1:1/none.jpg", "999", &dir).is_none());
    }
}

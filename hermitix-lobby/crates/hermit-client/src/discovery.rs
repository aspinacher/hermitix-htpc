//! 局域网服务端自动发现：mDNS/DNS-SD 浏览 + 手动地址兜底（ADR-018 v2）。
//!
//! 服务端经 jmDNS 发布 `_hermitix-lobby._tcp` 服务（SRV 端口 + TXT 元数据）；
//! 客户端用 mDNS-SD 浏览同网段实例。mDNS 不可用时由 UI 回退手动 IP/域名。
//!
//! 防风暴：mDNS 协议内建 known-answer suppression 与 querier 退避；
//! 客户端另加结果缓存 30s / 空结果冷却 5s；浏览停止即离组，无周期广播。
//! mDNS 完全不达的环境（AP 隔离）由设置页手动填地址兜底。

use std::sync::{Mutex, OnceLock};
use std::time::Instant;

/// mDNS 服务类型（与服务端发布一致）。
pub const SERVICE_TYPE: &str = "_hermitix-lobby._tcp.local.";

/// 空结果冷却期（ms）。
pub const DISCOVERY_COOLDOWN_MS: u64 = 5_000;
/// 有效结果缓存期（ms）。
pub const CACHE_TTL_MS: u64 = 30_000;

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscoveredServer {
    /// mDNS 主机名，如 "hermitix-lobby-abc.local."
    pub host: String,
    pub port: u16,
    /// 服务端发布的服务名（TXT 或实例名）
    pub name: String,
    /// 解析到的 IP（优先 IPv4）
    pub addresses: Vec<String>,
    /// 组装好的 base_url
    pub base_url: String,
}

pub fn looks_like_hermitix_lobby(body: &str) -> bool {
    body.contains("\"service\"") && body.contains("hermitix-lobby-server")
}

pub fn base_url_of(addresses: &[String], port: u16) -> String {
    let ip = addresses
        .iter()
        .find(|a| a.contains('.') && !a.contains(':'))
        .or_else(|| addresses.first());
    match ip {
        Some(ip) => format!("http://{ip}:{port}"),
        None => String::new(),
    }
}

/// TCP 健康探测兜底（mDNS 无结果时对候选端口探测）。
pub fn probe_http(ip: &str, port: u16) -> Option<String> {
    use std::io::{Read, Write};
    let addr = format!("{ip}:{port}");
    let timeout = std::time::Duration::from_millis(400);
    let mut stream = std::net::TcpStream::connect_timeout(&addr.parse().ok()?, timeout).ok()?;
    let _ = stream.set_read_timeout(Some(timeout));
    let _ = stream.set_write_timeout(Some(timeout));
    let _ = stream.write_all(
        format!("GET /healthz HTTP/1.1\r\nHost: {ip}\r\nConnection: close\r\n\r\n").as_bytes(),
    );
    let mut buf = String::new();
    let _ = stream.read_to_string(&mut buf);
    let body = buf.split("\r\n\r\n").nth(1).unwrap_or("");
    if looks_like_hermitix_lobby(body) {
        Some(String::from("hermitix-lobby"))
    } else {
        None
    }
}

/// 本机主 IPv4（UDP connect 技巧，不发包）。
pub fn local_ipv4() -> Option<std::net::IpAddr> {
    let s = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect("8.8.8.8:80").ok()?;
    Some(s.local_addr().ok()?.ip())
}

/// TCP 子网扫描兜底：mDNS 不可用/无结果时探测常见端口。
pub fn discover_by_tcp_scan(_timeout_ms: u64) -> Vec<DiscoveredServer> {
    let Some(std::net::IpAddr::V4(local)) = local_ipv4() else { return Vec::new() };
    let o = local.octets();
    let hosts: Vec<std::net::IpAddr> = (1u8..=254)
        .map(|d| std::net::IpAddr::V4(std::net::Ipv4Addr::new(o[0], o[1], o[2], d)))
        .collect();
    let ports: [u16; 2] = [8082, 8080];
    let found = std::sync::Arc::new(Mutex::new(Vec::new()));
    std::thread::scope(|scope| {
        let per = hosts.len().div_ceil(32).max(1);
        for chunk in hosts.chunks(per) {
            let chunk = chunk.to_vec();
            let found = found.clone();
            scope.spawn(move || {
                for ip in &chunk {
                    for p in ports {
                        if probe_http(&ip.to_string(), p).is_some() {
                            if let Ok(mut f) = found.lock() {
                                f.push(DiscoveredServer {
                                    host: ip.to_string(),
                                    port: p,
                                    name: String::from("hermitix-lobby"),
                                    addresses: vec![ip.to_string()],
                                    base_url: format!("http://{ip}:{p}"),
                                });
                            }
                            break;
                        }
                    }
                }
            });
        }
    });
    found.lock().map(|f| f.clone()).unwrap_or_default()
}

struct CacheEntry {
    at: Instant,
    servers: Vec<DiscoveredServer>,
}

static CACHE: OnceLock<Mutex<Option<CacheEntry>>> = OnceLock::new();

fn cache_cell() -> &'static Mutex<Option<CacheEntry>> {
    CACHE.get_or_init(|| Mutex::new(None))
}

/// UI/调用方入口：带缓存与冷却的 mDNS 浏览。
pub fn discover_cached(browse_ms: u64) -> Vec<DiscoveredServer> {
    {
        let guard = cache_cell().lock().unwrap_or_else(|e| e.into_inner());
        if let Some(e) = guard.as_ref() {
            let age_ms = e.at.elapsed().as_millis() as u64;
            if !e.servers.is_empty() && age_ms < CACHE_TTL_MS {
                return e.servers.clone();
            }
            if e.servers.is_empty() && age_ms < DISCOVERY_COOLDOWN_MS {
                return Vec::new();
            }
        }
    }
    let servers = discover_mdns(browse_ms);
    if let Ok(mut g) = cache_cell().lock() {
        *g = Some(CacheEntry { at: Instant::now(), servers: servers.clone() });
    }
    servers
}

/// 测试辅助：清空发现缓存。
pub fn reset_cache_for_tests() {
    if let Ok(mut g) = cache_cell().lock() {
        *g = None;
    }
}

/// 原始 mDNS 浏览（browse_ms 毫秒窗口）。
pub fn discover_mdns(browse_ms: u64) -> Vec<DiscoveredServer> {
    let Ok(mdns) = mdns_sd::ServiceDaemon::new() else {
        return Vec::new();
    };
    let receiver = match mdns.browse(SERVICE_TYPE) {
        Ok(r) => r,
        Err(_) => {
            let _ = mdns.shutdown();
            return Vec::new();
        }
    };
    let deadline = Instant::now() + std::time::Duration::from_millis(browse_ms);
    let mut servers: Vec<DiscoveredServer> = Vec::new();

    while Instant::now() < deadline {
        let remaining = deadline.saturating_duration_since(Instant::now());
        let Ok(event) = receiver.recv_deadline(Instant::now() + remaining) else {
            break;
        };
        if let mdns_sd::ServiceEvent::ServiceResolved(info) = event {
            let host = info.get_hostname().trim_end_matches('.').to_string();
            let port = info.get_port();
            let name = info
                .get_properties()
                .get_property_val_str("name")
                .map(String::from)
                .unwrap_or_else(|| info.get_fullname().trim_end_matches('.').to_string());
            let addresses: Vec<String> = info
                .get_addresses()
                .iter()
                .map(|a| a.to_string())
                .collect();
            if servers.iter().any(|s| s.host == host && s.port == port) {
                continue;
            }
            let base_url = base_url_of(&addresses, port);
            servers.push(DiscoveredServer {
                host,
                port,
                name,
                addresses,
                base_url,
            });
        }
    }
    let _ = mdns.shutdown();
    servers
}

/// 统一入口（UI 使用）：mDNS 优先 → TCP 扫描兜底。
pub fn discover_auto(mdns_ms: u64, tcp_ms: u64) -> Vec<DiscoveredServer> {
    let via_mdns = discover_cached(mdns_ms);
    if !via_mdns.is_empty() {
        return via_mdns;
    }
    let via_tcp = discover_by_tcp_scan(tcp_ms);
    if !via_tcp.is_empty() {
        return via_tcp;
    }
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn service_type_matches_publisher() {
        // 与服务端 jmDNS 注册类型一致（含点尾）
        assert_eq!(SERVICE_TYPE, "_hermitix-lobby._tcp.local.");
    }

    #[test]
    fn healthz_feature_match() {
        assert!(looks_like_hermitix_lobby("{\"service\":\"hermitix-lobby-server\",\"status\":\"ok\"}"));
        assert!(!looks_like_hermitix_lobby("{\"service\":\"nginx\"}"));
        assert!(!looks_like_hermitix_lobby(""));
    }

    #[test]
    fn base_url_prefers_ipv4() {
        let urls = base_url_of(
            &[String::from("fe80::1"), String::from("192.168.1.10")],
            8082,
        );
        assert_eq!(urls, "http://192.168.1.10:8082");
    }

    #[test]
    fn cache_constants_sane() {
        assert!(DISCOVERY_COOLDOWN_MS >= 3_000);
        assert!(CACHE_TTL_MS >= DISCOVERY_COOLDOWN_MS);
    }

    #[test]
    fn cached_browse_does_not_storm() {
        reset_cache_for_tests();
        // 无服务端环境：连续两次调用，第二次必须命中冷却零流量
        let _r1 = discover_cached(300);
        let r2 = discover_cached(300);
        assert_eq!(r2.len(), 0, "冷却期内应零流量");
    }

    #[test]
    fn tcp_scan_finds_local_listener() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut s = match stream { Ok(s) => s, Err(_) => break };
                let mut buf = [0u8; 256];
                let _ = std::io::Read::read(&mut s, &mut buf);
                let body = "{\"service\":\"hermitix-lobby-server\",\"status\":\"ok\"}";
                let resp = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{}", body.len(), body);
                let _ = std::io::Write::write_all(&mut s, resp.as_bytes());
            }
        });
        // 直接单点探测（不扫全网）
        assert!(probe_http("127.0.0.1", port).is_some(), "本地假服务端应被探测到");
    }

    #[test]
    fn tcp_probe_skips_foreign_service() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut s = match stream { Ok(s) => s, Err(_) => break };
                let mut buf = [0u8; 64];
                let _ = std::io::Read::read(&mut s, &mut buf);
                let _ = std::io::Write::write_all(&mut s, b"HTTP/1.1 200 OK\r\n\r\n{\"service\":\"other\"}");
            }
        });
        assert!(probe_http("127.0.0.1", port).is_none(), "非本服务不误报");
    }
}

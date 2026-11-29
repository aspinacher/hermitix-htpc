//! 局域网服务端自动发现：mDNS/DNS-SD 浏览 + TCP 子网扫描兜底（ADR-018 v2）。
//!
//! M2 拍平（B1：域禁 mdns-sd/reqwest 直依赖）：mDNS 浏览段整段删除，接线点留
//! net::discovery（`TODO(net-mdns)` + MDNS_SERVICE_TYPE 已留）；TCP 兜底的地址清单
//! 经 net::discovery::subnet_scan_plan 产出（B-11 端口集 47850/8082/8080）。
//! 服务端经 jmDNS 发布 `_hermitix._tcp` 服务；mDNS 不可用时由 TCP 扫描/设置页手动地址兜底。
//!
//! 防风暴：客户端结果缓存 30s / 空结果冷却 5s；mDNS 完全不达的环境（AP 隔离）由
//! 设置页手动填地址兜底（net::discovery::server_from_manual_input 归一口径）。

use std::sync::{Mutex, OnceLock};
use std::time::Instant;

use hermitix_net::discovery as net_discovery;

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

/// TCP 健康探测兜底（mDNS 无结果时对候选端口探测；纯 std TCP，1:1）。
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

/// 能力探测接线（04 §3.3 四级降级链，net::capability 实做）：候选 base_url → 能力集
/// （healthz → api/health → discover → meta/version；400ms 轻探针不经四队列）。
/// 错误经 net_to_hermit 归一 core 错误；版本门禁/plugins 合并由 net 负责。
pub async fn probe_capabilities(
    base_url: &str,
) -> Result<hermitix_net::capability::Capabilities, crate::core::HermitError> {
    hermitix_net::capability::fetch_capabilities(base_url)
        .await
        .map_err(crate::client::net_to_hermit)
}

/// TCP 子网扫描兜底：mDNS 不可用/无结果时探测常见端口。
/// M2 拍平：地址清单经 net::discovery::subnet_scan_plan 产出（/24 × SCAN_PORTS=768 址），
/// 逐址 probe_http，命中即停该主机余端口；8 线程 scope 分片（沿用旧并发口径）。
pub fn discover_by_tcp_scan(_timeout_ms: u64) -> Vec<DiscoveredServer> {
    let Some(std::net::IpAddr::V4(local)) = local_ipv4() else {
        return Vec::new();
    };
    let o = local.octets();
    let network = format!("{}.{}.{}.0/24", o[0], o[1], o[2]);
    let plan = net_discovery::subnet_scan_plan(&network);
    if plan.is_empty() {
        return Vec::new();
    }
    // 主机主序、端口辅序：每 hosts.len() 个连续项同属一主机（命中即 break）
    let groups: Vec<&[_]> = plan.chunks(net_discovery::SCAN_PORTS.len()).collect();
    let found = std::sync::Arc::new(Mutex::new(Vec::new()));
    std::thread::scope(|scope| {
        let per = groups.len().div_ceil(8).max(1);
        for chunk in groups.chunks(per) {
            let found = found.clone();
            scope.spawn(move || {
                for group in chunk {
                    for sa in *group {
                        let ip = sa.ip().to_string();
                        if probe_http(&ip, sa.port()).is_some() {
                            if let Ok(mut f) = found.lock() {
                                f.push(DiscoveredServer {
                                    host: ip.clone(),
                                    port: sa.port(),
                                    name: String::from("hermitix-lobby"),
                                    addresses: vec![ip.clone()],
                                    base_url: base_url_of(&[ip], sa.port()),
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

/// UI/调用方入口：带缓存与冷却的浏览（mDNS 优先；未接线期恒空，由 discover_auto 走 TCP 兜底）。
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
        *g = Some(CacheEntry {
            at: Instant::now(),
            servers: servers.clone(),
        });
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
///
/// M2 拍平（B1 禁 mdns-sd 直依赖）：mdns_sd 整段已删。接线点见 net::discovery 的
/// `TODO(net-mdns)`（ServiceDaemon::new + browse(MDNS_SERVICE_TYPE) 同步 receiver，
/// 消费 ServiceEvent::ServiceResolved → parse_txt_records → from_mdns），
/// 主理人统一补 `mdns-sd` workspace 依赖并接线后，把 net DiscoveredServer 映射回本结构。
/// 接线前本函数恒返回空表（discover_auto 的 TCP 兜底接管，AP 隔离环境用手动地址兜底）。
pub fn discover_mdns(_browse_ms: u64) -> Vec<DiscoveredServer> {
    Vec::new()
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
    fn healthz_feature_match() {
        assert!(looks_like_hermitix_lobby(
            "{\"service\":\"hermitix-lobby-server\",\"status\":\"ok\"}"
        ));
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
        // 编译期常量不变式用 const 断言表达（勿退化为运行期 assert!，clippy 1.100 会判常值断言）
        const _: () = assert!(DISCOVERY_COOLDOWN_MS >= 3_000);
        const _: () = assert!(CACHE_TTL_MS >= DISCOVERY_COOLDOWN_MS);
    }

    #[test]
    fn cached_browse_does_not_storm() {
        reset_cache_for_tests();
        // 无服务端环境（mDNS 未接线期 discover_mdns 恒空）：连续两次调用，第二次必须命中冷却零流量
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
                let mut s = match stream {
                    Ok(s) => s,
                    Err(_) => break,
                };
                let mut buf = [0u8; 256];
                let _ = std::io::Read::read(&mut s, &mut buf);
                let body = "{\"service\":\"hermitix-lobby-server\",\"status\":\"ok\"}";
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = std::io::Write::write_all(&mut s, resp.as_bytes());
            }
        });
        // 直接单点探测（不扫全网）
        assert!(
            probe_http("127.0.0.1", port).is_some(),
            "本地假服务端应被探测到"
        );
    }

    #[test]
    fn tcp_probe_skips_foreign_service() {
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
                    b"HTTP/1.1 200 OK\r\n\r\n{\"service\":\"other\"}",
                );
            }
        });
        assert!(probe_http("127.0.0.1", port).is_none(), "非本服务不误报");
    }
}

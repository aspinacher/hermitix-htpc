//! mDNS + TCP 兜底联调：无 mDNS 时应经 TCP 扫描发现容器服务。
#[test]
fn discover_live_or_tcp_fallback() {
    hermit_client::discovery::reset_cache_for_tests();
    let mdns = hermit_client::discovery::discover_mdns(1200);
    eprintln!("[mdns] found {}", mdns.len());
    if mdns.is_empty() {
        let tcp = hermit_client::discovery::discover_by_tcp_scan(600);
        eprintln!("[tcp] found {}", tcp.len());
        for s in &tcp {
            eprintln!("[tcp-live] {} -> {}", s.host, s.base_url);
        }
    } else {
        for s in &mdns {
            eprintln!("[mdns-live] {} -> {}", s.host, s.base_url);
        }
    }
}

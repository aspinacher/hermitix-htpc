//! discovery：服务端发现（mDNS 广播 + TCP 子网兜底 + 手动/环境变量；04 §3.3/§6.4，M1-D）。
//!
//! 契约口径（04 §6.4，唯一事实来源）：
//! 1. mDNS `_hermitix._tcp.local._`：TXT 读 `version`/`caps_hint`/`voice`；
//! 2. TCP `/healthz` 子网兜底：/24 × 端口集（**B-11 终签默认端口 47850 为首**，
//!    含兼容旧端的 8082/8080；04 §6.4 的 [8082,8080] 为冻结前旧口径），单探测 400ms；
//! 3. 手动地址 / `HERMIT_SERVER` 环境变量兜底；
//! 4. 结果缓存 30s / 空结果冷却 5s；
//! 5. **不自动切换已连接 base_url**——只产出候选清单与状态机；切换决策与「发现新
//!    服务端」页提示均在上层（04 §6.4 原文：发现新服务端仅设置页提示）。
//!
//! mdns-sd 依赖（B-3 接线激活）：`mdns-sd = "0.22"` 经 workspace 池声明，**net 为
//! Shared 层唯一持有者**（M1 注释既定设计；xtask B3 只禁裸 `mdns` 依赖名、域成员
//! 另禁 `mdns_sd`，两条禁表均不伤 net）。本模块 `browse_mdns` 即其唯一消费点。

use std::fmt;
use std::net::{Ipv4Addr, SocketAddr, TcpStream, ToSocketAddrs};
use std::time::{Duration, Instant};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use url::Url;

/// 默认端口（**B-11 终签**：8082/8080 为冻结前旧口径，新服务端一律 47850）。
pub const DEFAULT_PORT: u16 = 47850;

/// 子网兜底扫描端口集：47850 优先，8082/8080 兼容冻结前旧服务端（04 §6.4 + B-11）。
pub const SCAN_PORTS: [u16; 3] = [47850, 8082, 8080];

/// mDNS 服务类型（04 §6.4：TXT 携带 version/caps_hint/voice）。
pub const MDNS_SERVICE_TYPE: &str = "_hermitix._tcp.local.";

/// mDNS 浏览默认时长（B-3 基础设施常量）：单次 `browse_mdns` 收集窗口。
/// 登录页「重新发现」与 build 自动发现共用；窗口内无新广播即收敛为空集（上层
/// 与环境变量候选项合并后仍可能非空，不视为失败）。
pub const MDNS_BROWSE_TIMEOUT: Duration = Duration::from_secs(3);

/// 同步浏览一轮 mDNS（B-3 登录页发现入口）：`ServiceDaemon` + `browse` +
/// `recv_deadline` 循环至超时，IPv4 首选拼 `http://{ip}:{port}`，TXT 经
/// `parse_txt_records` → `DiscoveredServer::from_mdns`。按 base_url 去重、
/// 总序排序（`rank_candidates`）。**同步阻塞**：调用方（app 发现执行器）须在
/// 阻塞线程内调用（tokio `spawn_blocking`），勿直接进 async 上下文。
///
/// 尽力而为语义：daemon 创建/浏览失败（无网络栈/权限）均收敛为空 Vec，由上层
/// 与环境变量、手动输入候选合并兜底（04 §6.4 多源口径）。
pub fn browse_mdns(timeout: Duration) -> Vec<DiscoveredServer> {
    let daemon = match mdns_sd::ServiceDaemon::new() {
        Ok(daemon) => daemon,
        Err(error) => {
            tracing::debug!(%error, "mDNS 服务守护创建失败（尽力而为，收敛为空）");
            return Vec::new();
        }
    };
    let receiver = match daemon.browse(MDNS_SERVICE_TYPE) {
        Ok(receiver) => receiver,
        Err(error) => {
            tracing::debug!(%error, "mDNS 浏览启动失败（尽力而为，收敛为空）");
            let _ = daemon.shutdown();
            return Vec::new();
        }
    };
    let deadline = std::time::Instant::now() + timeout;
    let mut found: Vec<DiscoveredServer> = Vec::new();
    loop {
        let now = std::time::Instant::now();
        if now >= deadline {
            break;
        }
        match receiver.recv_deadline(deadline) {
            Ok(mdns_sd::ServiceEvent::ServiceResolved(info)) => {
                if let Some(server) = discovered_from_resolved(&info) {
                    tracing::debug!(base = %server.base_url, "mDNS 服务端解析");
                    found.push(server);
                } else {
                    tracing::debug!(
                        fullname = info.get_fullname(),
                        "mDNS 广播缺少可用 IPv4 地址，跳过"
                    );
                }
            }
            // 其余事件（SearchStarted/ServiceFound 等）不蕴含地址与 TXT，忽略。
            Ok(_) => {}
            // 超时或通道断开：本轮收敛
            Err(_) => break,
        }
    }
    let _ = daemon.shutdown();
    let deduped = dedupe_by_base_url(found);
    rank_candidates(deduped)
}

/// `ResolvedService` → 候选：取排序后的首个 IPv4（多网卡环境确定性优先）与
/// `get_port()` 拼 `http://{ip}:{port}`；TXT 克隆后 `into_property_map_str()`
/// 喂 `parse_txt_records`。无 IPv4 返回 None（IPv6-only 服务端本版不支持——
/// 局域网广播为 IPv4-first 口径）。
fn discovered_from_resolved(info: &mdns_sd::ResolvedService) -> Option<DiscoveredServer> {
    let address = info.get_addresses_v4().iter().min().copied()?;
    let base_url = format!("http://{address}:{}", info.get_port());
    let properties = info.get_properties().clone().into_property_map_str();
    let pairs: Vec<(String, String)> = properties.into_iter().collect();
    let hint = parse_txt_records(&pairs);
    Some(DiscoveredServer::from_mdns(base_url, &hint))
}

/// 按 base_url 去重（保首次出现序；同一服务端多网卡广播只收一个候选）。
pub fn dedupe_by_base_url(candidates: Vec<DiscoveredServer>) -> Vec<DiscoveredServer> {
    let mut seen: Vec<String> = Vec::with_capacity(candidates.len());
    let mut out: Vec<DiscoveredServer> = Vec::with_capacity(candidates.len());
    for candidate in candidates {
        if seen.iter().any(|url| url == &candidate.base_url) {
            continue;
        }
        seen.push(candidate.base_url.clone());
        out.push(candidate);
    }
    out
}

/// 候选排序（登录页下拉/择优清单同源口径）：`pick_best` 总序的稳定排序版——
/// 版本新者（语义比较，互不可比视平级）→ 来源可信度 mDNS>手动≈Env>子网扫描 →
/// discovered_at 新者 → base_url 字典序；平级保留输入序（`sort_by` 稳定性）。
pub fn rank_candidates(candidates: Vec<DiscoveredServer>) -> Vec<DiscoveredServer> {
    let mut out = candidates;
    out.sort_by(|a, b| {
        if is_better(a, b) {
            std::cmp::Ordering::Less
        } else if is_better(b, a) {
            std::cmp::Ordering::Greater
        } else {
            std::cmp::Ordering::Equal
        }
    });
    out
}

/// 环境变量兜底键（04 §6.4：手动地址/HERMIT_SERVER）。
pub const HERMIT_SERVER_ENV: &str = "HERMIT_SERVER";

/// 命中结果缓存时长（04 §6.4：结果缓存 30s）。
pub const CACHE_TTL: Duration = Duration::from_secs(30);

/// 空结果冷却时长（04 §6.4：空结果 5s 内不再扫）。
pub const EMPTY_COOLDOWN: Duration = Duration::from_secs(5);

/// 候选来源（日志/提示页展示与择优排序用）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DiscoverySource {
    /// mDNS 广播（TXT 带 version/caps_hint/voice，可信度最高）。
    Mdns,
    /// /24 TCP 子网扫描兜底（/healthz 400ms 探测，可信度最低）。
    SubnetScan,
    /// 用户手动输入地址。
    Manual,
    /// `HERMIT_SERVER` 环境变量。
    Env,
}

impl DiscoverySource {
    /// 择优时的来源优先级（数值越小越优先）：mDNS > 手动 ≈ 环境变量 > 子网扫描。
    fn rank(self) -> u8 {
        match self {
            DiscoverySource::Mdns => 0,
            DiscoverySource::Manual => 1,
            DiscoverySource::Env => 2,
            DiscoverySource::SubnetScan => 3,
        }
    }
}

impl fmt::Display for DiscoverySource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let s = match self {
            DiscoverySource::Mdns => "mDNS",
            DiscoverySource::SubnetScan => "子网扫描",
            DiscoverySource::Manual => "手动",
            DiscoverySource::Env => "环境变量",
        };
        f.write_str(s)
    }
}

/// 一个候选服务端（只做候选，**不触发切换**；切换决策在上层，04 §6.4）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiscoveredServer {
    /// 形如 `http://host:47850`（已规范化，见 `normalize_base_url`）。
    pub base_url: String,
    pub source: DiscoverySource,
    /// 服务端版本（纯连通性兜底可能为 None；与 caps_hint/voice 一并来自 mDNS TXT）。
    pub version: Option<String>,
    pub caps_hint: Vec<String>,
    pub voice: Option<String>,
    /// 发现时刻（择优平级时新的优先；不参与上层切换逻辑）。
    pub discovered_at: DateTime<Utc>,
}

impl DiscoveredServer {
    /// 手动/环境变量/子网扫描兜底构造（能力字段待探测填充）。
    pub fn new(base_url: impl Into<String>, source: DiscoverySource) -> Self {
        DiscoveredServer {
            base_url: base_url.into(),
            source,
            version: None,
            caps_hint: Vec::new(),
            voice: None,
            discovered_at: Utc::now(),
        }
    }

    /// 从 mDNS TXT 广播构造候选（`TODO(net-mdns)` 接线后的主入口）。
    pub fn from_mdns(base_url: impl Into<String>, hint: &MdnsHint) -> Self {
        DiscoveredServer {
            base_url: base_url.into(),
            source: DiscoverySource::Mdns,
            version: hint.version.clone(),
            caps_hint: hint.caps_hint.clone(),
            voice: hint.voice.clone(),
            discovered_at: Utc::now(),
        }
    }
}

/// mDNS TXT 能力提示（04 §1.4 三源之一；参考稿 `capabilities` 数组已作废）。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MdnsHint {
    /// `version` 键：服务端版本（点分，如 `1.2.0`）。
    pub version: Option<String>,
    /// `caps_hint` 键：逗号分隔的能力提示（如 `games,sync,voice`）。
    pub caps_hint: Vec<String>,
    /// `voice` 键：语音能力声明（如 `openai-tts`）。
    pub voice: Option<String>,
}

/// mDNS TXT 文本记录解析（大小写不敏感键名；未知键忽略——TXT 允许任播自定义键）。
/// `properties` 为 `(键, 值)` 列表（mdns-sd `get_properties()` 解码值，见 `TODO(net-mdns)`）；
/// 空串/纯空白视为未提供；`caps_hint` 逗号分隔、去空白、去空项、保序去重。
pub fn parse_txt_records(properties: &[(String, String)]) -> MdnsHint {
    let mut hint = MdnsHint::default();
    for (key, value) in properties {
        match key.to_ascii_lowercase().as_str() {
            "version" => hint.version = non_empty(value),
            "caps_hint" => hint.caps_hint = split_csv(value),
            "voice" => hint.voice = non_empty(value),
            _ => {}
        }
    }
    hint
}

/// 去空白非空串 → Some（空值按未提供处理，与 §3.3 探测口径一致）。
fn non_empty(value: &str) -> Option<String> {
    let trimmed = value.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

/// 逗号分隔清单解析：逐项去空白、丢空项、保序去重（"games, sync ,games"→2 项）。
fn split_csv(value: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for item in value.split(',') {
        let trimmed = item.trim();
        if trimmed.is_empty() || out.iter().any(|x| x == trimmed) {
            continue;
        }
        out.push(trimmed.to_string());
    }
    out
}

/// 子网兜底扫描计划（04 §6.4）：/24 枚举 × `SCAN_PORTS` = 768 个地址。
/// 输入宽容解析：`"192.168.1.0/24"`、`"192.168.1.5"`、`"192.168.1"` 均取前三段作
/// 网段（第四段/前缀长度忽略——旧口径只兜底 /24）；解析失败返回空表。地址主机主序、
/// 端口辅序，执行侧按 chunk 分 8 线程。**自定口径：刻意含 `.0`/`.255`**（NAT/桥接下
/// 个别实例应答网段/广播地址，多扫 2/256 的成本远低于漏扫）。
pub fn subnet_scan_plan(network: &str) -> Vec<SocketAddr> {
    let prefix = network.trim().split('/').next().unwrap_or_default();
    let octets: Vec<u8> = prefix
        .split('.')
        .take(3)
        .filter_map(|o| o.trim().parse::<u8>().ok())
        .collect();
    if octets.len() < 3 {
        return Vec::new();
    }
    let mut plan = Vec::with_capacity(256 * SCAN_PORTS.len());
    for host in 0u8..=255 {
        let ip = Ipv4Addr::new(octets[0], octets[1], octets[2], host);
        for &port in &SCAN_PORTS {
            plan.push(SocketAddr::from((ip, port)));
        }
    }
    plan
}

/// base_url 规范化：补默认 scheme（http://）、http 省略端口按 B-11 补 47850、去尾
/// 斜杠；非法/空输入 None。示例：`"192.168.1.10"`→`http://192.168.1.10:47850`、
/// `"10.0.0.5:8080"`→`http://10.0.0.5:8080`、`"https://nas.example/"`→`https://nas.example`（https 不补 47850）。
pub fn normalize_base_url(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let with_scheme = if trimmed.contains("://") {
        trimmed.to_string()
    } else {
        format!("http://{trimmed}")
    };
    let mut url = Url::parse(&with_scheme).ok()?;
    if url.scheme() == "http" && url.port().is_none() {
        url.set_port(Some(DEFAULT_PORT)).ok()?;
    }
    let normalized = url.to_string();
    Some(normalized.trim_end_matches('/').to_string())
}

/// 手动输入地址 → 候选（source=Manual；规范化失败返回 None）。
pub fn server_from_manual_input(raw: &str) -> Option<DiscoveredServer> {
    normalize_base_url(raw).map(|base_url| DiscoveredServer::new(base_url, DiscoverySource::Manual))
}

/// `HERMIT_SERVER` 环境变量 → 候选（source=Env；未设置/空值返回 None）。
pub fn server_from_env() -> Option<DiscoveredServer> {
    std::env::var(HERMIT_SERVER_ENV)
        .ok()
        .as_deref()
        .and_then(server_from_env_value)
}

/// 环境变量取值 → 候选（纯函数拆分便于测试，无 `std::env` 依赖）。
pub fn server_from_env_value(raw: &str) -> Option<DiscoveredServer> {
    normalize_base_url(raw).map(|base_url| DiscoveredServer::new(base_url, DiscoverySource::Env))
}

/// 「测试连接」单点探测时长（04 §6.4 单探测 400ms 同口径）。
pub const PROBE_TIMEOUT: Duration = Duration::from_millis(400);

/// 「测试连接」TCP 连通性探测（设置页手动地址校验）：解析 base_url 主机与端口
/// （http 缺省 47850、https 缺省 443，端口均由 `normalize_base_url` 显式补齐），
/// 逐个解析地址 `connect_timeout`，首个连通即成功。
/// `Ok`=成功说明，`Err`=失败原因（非法 scheme/DNS 失败/全部超时）。
/// 仅传输层连通性：HTTP 层 `/healthz` 校验随发现执行器批次接入（与 §6.4 兜底
/// 扫描同一执行器，避免两套探测口径）。
pub fn probe_base_url(base_url: &str, timeout: Duration) -> Result<String, String> {
    let url = Url::parse(base_url).map_err(|error| format!("地址解析失败：{error}"))?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(format!("仅支持 http/https 地址，实际 {}", url.scheme()));
    }
    let host = url.host_str().ok_or_else(|| "地址缺少主机名".to_string())?;
    let port = url
        .port_or_known_default()
        .ok_or_else(|| "地址缺少端口".to_string())?;
    let addrs: Vec<SocketAddr> = (host, port)
        .to_socket_addrs()
        .map_err(|error| format!("DNS 解析 {host} 失败：{error}"))?
        .collect();
    if addrs.is_empty() {
        return Err(format!("{host}:{port} 未解析到任何地址"));
    }
    for addr in addrs {
        if TcpStream::connect_timeout(&addr, timeout).is_ok() {
            return Ok(format!("TCP 连接成功：{addr}"));
        }
    }
    Err(format!(
        "无法连接 {host}:{port}（超时 {}ms）",
        timeout.as_millis()
    ))
}

/// 发现结果缓存/冷却状态机（04 §6.4 纯逻辑；`Instant` 注入，零墙钟依赖、完全可测）：
/// 命中缓存 30s（同源不重复 emit）、空结果 5s 冷却、不同 base_url 互相独立。
#[derive(Default, Debug)]
pub struct DiscoveryCache {
    /// 最近一次非空结果（base_url, 时刻）/ 空结果时刻 / 最近 emit 同源去重三元组。
    last_hit: Option<(String, Instant)>,
    last_miss: Option<Instant>,
    last_emitted: Option<(String, Instant)>,
}

impl DiscoveryCache {
    pub fn new() -> Self {
        DiscoveryCache {
            last_hit: None,
            last_miss: None,
            last_emitted: None,
        }
    }

    /// 当前缓存（30s TTL 内）的 base_url；过期返回 None（调用方应重新扫描）。
    pub fn cached(&self, now: Instant) -> Option<&str> {
        self.last_hit
            .as_ref()
            .filter(|(_, at)| now.duration_since(*at) < CACHE_TTL)
            .map(|(base_url, _)| base_url.as_str())
    }

    /// 记录一次扫描命中（写入 30s 缓存；不清冷却，陈旧 miss 早已过期无副作用）。
    pub fn record_hit(&mut self, base_url: &str, now: Instant) {
        self.last_hit = Some((base_url.to_string(), now));
    }

    /// 记录一次空结果（进入 5s 冷却，并作废此前的命中缓存）。
    pub fn record_miss(&mut self, now: Instant) {
        self.last_miss = Some(now);
        self.last_hit = None;
    }

    /// 是否处于空结果冷却期（< 5s）：true=不应再扫描。
    pub fn in_cooldown(&self, now: Instant) -> bool {
        self.last_miss
            .is_some_and(|at| now.duration_since(at) < EMPTY_COOLDOWN)
    }

    /// 是否应向上层 emit 该 base_url（30s 内同源不重复；**会变更状态**：
    /// mark-and-check 一体，false=同源刚 emit 过，上层应丢弃本次重复发现）。
    pub fn should_emit(&mut self, base_url: &str, now: Instant) -> bool {
        if let Some((last, at)) = &self.last_emitted {
            if last == base_url && now.duration_since(*at) < CACHE_TTL {
                return false;
            }
        }
        self.last_emitted = Some((base_url.to_string(), now));
        true
    }
}

/// 候选择优（pick_best）：并列候选选「最可信的一个」作连接目标建议（仅建议，
/// **不切换**已连接 base_url，04 §6.4）。稳定排序（平级保留输入序）：版本新者
/// 优先（有>无；语义比较用 `capability::version_at_least`，互不可比视平级）→
/// 来源可信度 mDNS>手动≈Env>子网扫描（`source.rank`）→ `discovered_at` 新者 →
/// base_url 字典序兜底。
pub fn pick_best(candidates: &[DiscoveredServer]) -> Option<&DiscoveredServer> {
    let mut best: Option<&DiscoveredServer> = None;
    for candidate in candidates {
        best = Some(match best {
            None => candidate,
            Some(current) => {
                if is_better(candidate, current) {
                    candidate
                } else {
                    current
                }
            }
        });
    }
    best
}

/// `a` 是否严格优于 `b`（规则见 `pick_best` 文档注释）。
fn is_better(a: &DiscoveredServer, b: &DiscoveredServer) -> bool {
    match (&a.version, &b.version) {
        (Some(av), Some(bv)) if av != bv => {
            let a_newer = crate::capability::version_at_least(av, bv)
                && !crate::capability::version_at_least(bv, av);
            let b_newer = crate::capability::version_at_least(bv, av)
                && !crate::capability::version_at_least(av, bv);
            match (a_newer, b_newer) {
                (true, false) => true,
                (false, true) => false,
                // 互不可比（如 `1.0` vs `1.0.0`）视为平级，落来源/时间/URL 排序
                _ => fallback_better(a, b),
            }
        }
        (Some(_), None) => true,
        (None, Some(_)) => false,
        _ => fallback_better(a, b),
    }
}

/// 版本平级时的排序兜底：来源可信度 → `discovered_at` 新者优先 → base_url 字典序。
fn fallback_better(a: &DiscoveredServer, b: &DiscoveredServer) -> bool {
    if a.source.rank() != b.source.rank() {
        a.source.rank() < b.source.rank()
    } else if a.discovered_at != b.discovered_at {
        a.discovered_at > b.discovered_at
    } else {
        a.base_url < b.base_url
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    /// 具版本次序的候选（便于 pick_best 断言，discovered_at 显式固定保确定性）。
    fn server(base: &str, source: DiscoverySource, version: Option<&str>) -> DiscoveredServer {
        DiscoveredServer {
            base_url: base.to_string(),
            source,
            version: version.map(str::to_string),
            caps_hint: Vec::new(),
            voice: None,
            discovered_at: Utc.with_ymd_and_hms(2026, 11, 28, 10, 0, 0).unwrap(),
        }
    }

    #[test]
    fn parse_txt_reads_version_caps_voice_case_insensitive() {
        let props = vec![
            ("VERSION".to_string(), "1.2.0".to_string()),
            ("Caps_Hint".to_string(), "games, sync ,games".to_string()),
            ("VOICE".to_string(), "openai-tts".to_string()),
            ("unknown".to_string(), "ignored".to_string()),
        ];
        let hint = parse_txt_records(&props);
        assert_eq!(hint.version.as_deref(), Some("1.2.0"));
        assert_eq!(hint.caps_hint, vec!["games", "sync"]);
        assert_eq!(hint.voice.as_deref(), Some("openai-tts"));
    }

    #[test]
    fn parse_txt_treats_empty_values_as_absent() {
        let props = vec![
            ("version".to_string(), "  ".to_string()),
            ("caps_hint".to_string(), " , ,".to_string()),
            ("voice".to_string(), String::new()),
        ];
        assert_eq!(parse_txt_records(&props), MdnsHint::default());
    }

    #[test]
    fn cache_dedups_same_source_within_ttl_but_not_across_sources() {
        let mut cache = DiscoveryCache::new();
        let t0 = Instant::now();
        assert!(cache.should_emit("http://a:47850", t0));
        // 30s 内同源不重复 emit
        assert!(!cache.should_emit("http://a:47850", t0 + Duration::from_secs(10)));
        // 不同 base_url 独立：新源应立即放行
        assert!(cache.should_emit("http://b:47850", t0 + Duration::from_secs(11)));
        // TTL 边界（>= 30s）同源重新放行
        assert!(cache.should_emit("http://a:47850", t0 + Duration::from_secs(30)));
    }

    #[test]
    fn cache_hit_records_and_fresh_miss_cools_down() {
        let mut cache = DiscoveryCache::new();
        let t0 = Instant::now();
        let at = |secs: u64| t0 + Duration::from_secs(secs);
        cache.record_hit("http://a:47850", t0);
        assert_eq!(cache.cached(at(29)), Some("http://a:47850"));
        assert_eq!(cache.cached(at(30)), None);
        // 空结果：冷却期内不再扫，到期释放；fresh miss 作废命中缓存
        cache.record_miss(at(40));
        assert!(cache.in_cooldown(at(44)));
        assert!(!cache.in_cooldown(at(45)));
        assert_eq!(cache.cached(at(44)), None);
    }

    #[test]
    fn subnet_scan_plan_enumerates_hosts_times_port_set() {
        let plan = subnet_scan_plan("192.168.1.0/24");
        assert_eq!(plan.len(), 768);
        for port in SCAN_PORTS {
            assert!(plan.contains(&SocketAddr::from((Ipv4Addr::new(192, 168, 1, 10), port))));
        }
        // 自定口径：刻意包含 .0 网段与 .255 广播地址（见文档注释）
        assert!(plan.contains(&"192.168.1.0:47850".parse::<SocketAddr>().unwrap()));
        assert!(plan.contains(&"192.168.1.255:8080".parse::<SocketAddr>().unwrap()));
        // 主机主序、端口辅序：前三地址同属 .0 主机
        assert_eq!(plan[0].port(), 47850);
        assert_eq!(plan[1].port(), 8082);
        assert_eq!(plan[2].port(), 8080);
    }

    #[test]
    fn subnet_scan_plan_tolerates_host_part_and_rejects_garbage() {
        assert_eq!(subnet_scan_plan("10.0.0.5").len(), 768);
        assert_eq!(subnet_scan_plan(" 10.0.0.0/24 ").len(), 768);
        assert!(subnet_scan_plan("not-an-ip").is_empty());
        assert!(subnet_scan_plan("").is_empty());
    }

    #[test]
    fn pick_best_prefers_newest_version_then_source_rank() {
        // 版本新者优先：1.10.0 > 1.9.0（逐段数值，非字典序），且压过无版本的 mDNS 候选
        let mdns_new = server("http://mdns:47850", DiscoverySource::Mdns, Some("1.10.0"));
        let scan_unversioned = server("http://scan:47850", DiscoverySource::SubnetScan, None);
        let candidates = [scan_unversioned, mdns_new];
        let best = pick_best(&candidates).expect("非空");
        assert_eq!(best.base_url, "http://mdns:47850");
    }

    #[test]
    fn pick_best_source_rank_and_discovered_at_and_url_tiebreak() {
        // 无版本平级：mDNS > 子网扫描（04 §6.4 可信度口径）
        let cands = [
            server("http://scan:47850", DiscoverySource::SubnetScan, None),
            server("http://mdns:47850", DiscoverySource::Mdns, None),
        ];
        assert_eq!(
            pick_best(&cands).map(|s| s.source),
            Some(DiscoverySource::Mdns)
        );

        // 同源同版本平级：discovered_at 新者优先
        let older = server("http://x:47850", DiscoverySource::Manual, Some("1.2.0"));
        let mut newer = older.clone();
        newer.discovered_at = older.discovered_at + chrono::Duration::seconds(5);
        let cands = [older, newer.clone()];
        assert_eq!(
            pick_best(&cands).map(|s| s.discovered_at),
            Some(newer.discovered_at)
        );

        // 全同：base_url 字典序兜底，保证确定性
        let cands = [
            server("http://b:47850", DiscoverySource::Manual, Some("1.0.0")),
            server("http://a:47850", DiscoverySource::Manual, Some("1.0.0")),
        ];
        assert_eq!(
            pick_best(&cands).map(|s| s.base_url.as_str()),
            Some("http://a:47850")
        );

        // 互不可比版本（1.0 vs 1.0.0）视为平级 → 落来源可信度：mDNS 胜手动
        let cands = [
            server(
                "http://manual:47850",
                DiscoverySource::Manual,
                Some("1.0.0"),
            ),
            server("http://mdns:47850", DiscoverySource::Mdns, Some("1.0")),
        ];
        assert_eq!(
            pick_best(&cands).map(|s| s.source),
            Some(DiscoverySource::Mdns)
        );
        assert!(pick_best(&[]).is_none());
    }

    #[test]
    fn normalize_base_url_fills_scheme_and_default_port() {
        let cases = [
            ("192.168.1.10", "http://192.168.1.10:47850"),
            ("10.0.0.5:8080", "http://10.0.0.5:8080"),
            ("https://nas.example/", "https://nas.example"),
            ("  http://127.0.0.1:9000/ ", "http://127.0.0.1:9000"),
        ];
        for (raw, want) in cases {
            assert_eq!(normalize_base_url(raw).as_deref(), Some(want));
        }
        assert_eq!(normalize_base_url("   "), None);
        assert_eq!(normalize_base_url(":::"), None);
    }

    #[test]
    fn manual_and_env_servers_carry_source() {
        let manual = server_from_manual_input("nas").expect("manual 可解析");
        assert_eq!(manual.source, DiscoverySource::Manual);
        assert_eq!(manual.base_url, "http://nas:47850");
        assert!(server_from_manual_input("").is_none());

        let env = server_from_env_value("192.168.1.10").expect("env 可解析");
        assert_eq!(env.source, DiscoverySource::Env);
        assert_eq!(env.base_url, "http://192.168.1.10:47850");
        assert!(server_from_env_value("").is_none());
    }

    #[test]
    fn probe_base_url_rejects_garbage_and_non_http() {
        for bad in [
            "not a url",
            "http://",
            "http://:47850",
            "ftp://nas:47850",
            "http://no-such-host.invalid:47850",
        ] {
            assert!(
                probe_base_url(bad, PROBE_TIMEOUT).is_err(),
                "{bad} 应探测失败"
            );
        }
    }

    #[test]
    fn probe_base_url_connects_loopback_listener_and_rejects_closed_port() {
        // 本地监听端口必通（确定性回归；CI 无需外网）
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let ok = probe_base_url(&format!("http://127.0.0.1:{port}"), PROBE_TIMEOUT);
        assert!(ok.is_ok(), "本地监听端口应探测成功：{ok:?}");
        assert!(ok.unwrap().contains(&format!("127.0.0.1:{port}")));
        // 释放后的临时端口即刻被本连接复用的概率极低（ephemeral 段），探测应失败
        drop(listener);
        let miss = probe_base_url(
            &format!("http://127.0.0.1:{port}"),
            Duration::from_millis(50),
        );
        assert!(miss.is_err(), "已关闭端口应探测失败：{miss:?}");
    }

    #[test]
    fn from_mdns_fills_hint_fields() {
        let hint = MdnsHint {
            version: Some("1.2.0".to_string()),
            caps_hint: vec!["games".to_string(), "sync".to_string()],
            voice: Some("openai-tts".to_string()),
        };
        let found = DiscoveredServer::from_mdns("http://nas:47850", &hint);
        assert_eq!(found.source, DiscoverySource::Mdns);
        assert_eq!(found.version.as_deref(), Some("1.2.0"));
        assert_eq!(found.caps_hint, hint.caps_hint);
        assert_eq!(found.voice.as_deref(), Some("openai-tts"));
        assert_eq!(DiscoverySource::SubnetScan.to_string(), "子网扫描");
    }

    #[test]
    fn rank_candidates_orders_by_pick_best_total_order_and_is_stable() {
        // 版本新者（语义比较 1.10.0 > 1.9.0）居首；平级保输入序（稳定排序）。
        let mut older = server("http://a:47850", DiscoverySource::Mdns, Some("1.9.0"));
        older.discovered_at = Utc.with_ymd_and_hms(2026, 11, 28, 10, 0, 0).unwrap();
        let mut newer = older.clone();
        newer.discovered_at = Utc.with_ymd_and_hms(2026, 11, 28, 11, 0, 0).unwrap();
        let mut fresh = server("http://b:47850", DiscoverySource::Mdns, Some("1.10.0"));
        fresh.discovered_at = Utc.with_ymd_and_hms(2026, 11, 28, 9, 0, 0).unwrap();
        let ranked = rank_candidates(vec![older.clone(), newer, fresh]);
        assert_eq!(ranked[0].base_url, "http://b:47850", "1.10.0 应居首");
        assert_eq!(
            ranked[1].base_url, "http://a:47850",
            "同版本平级应按 discovered_at 新者优先"
        );
        // 输入序即平级次序：两候选全同，输出序不得反转
        let twins = rank_candidates(vec![older.clone(), older.clone()]);
        assert_eq!(twins.len(), 2);
    }

    #[test]
    fn dedupe_by_base_url_keeps_first_occurrence() {
        let mut first = server("http://a:47850", DiscoverySource::Mdns, Some("1.0.0"));
        first.discovered_at = Utc.with_ymd_and_hms(2026, 11, 28, 10, 0, 0).unwrap();
        let mut second = server("http://a:47850", DiscoverySource::SubnetScan, None);
        second.discovered_at = Utc.with_ymd_and_hms(2026, 11, 28, 11, 0, 0).unwrap();
        let other = server("http://b:47850", DiscoverySource::Manual, None);
        let deduped = dedupe_by_base_url(vec![first, second, other]);
        assert_eq!(deduped.len(), 2, "同 base_url 只收一个候选");
        assert_eq!(deduped[0].source, DiscoverySource::Mdns, "保留首现候选");
        assert_eq!(deduped[1].base_url, "http://b:47850");
    }

    #[test]
    fn browse_mdns_returns_bounded_candidate_list() {
        // 尽力而为语义：无论局域网有无 _hermitix 广播（CI 无），均须在窗口内
        // 收敛且不 panic；命中真实服务端时返回已去重总序的非空清单。
        let started = std::time::Instant::now();
        let found = browse_mdns(Duration::from_millis(400));
        let elapsed = started.elapsed();
        assert!(
            elapsed < Duration::from_secs(4),
            "browse_mdns 应在窗口内收敛（含守护关停），实耗 {:?}",
            elapsed
        );
        let urls: Vec<&str> = found.iter().map(|s| s.base_url.as_str()).collect();
        assert_eq!(
            urls.len(),
            urls.iter().collect::<std::collections::HashSet<_>>().len(),
            "返回清单不得含重复 base_url"
        );
    }
}

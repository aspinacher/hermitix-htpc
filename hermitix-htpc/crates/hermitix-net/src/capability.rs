//! capability：能力集探测与协商（COM-16；04 §1.4/§3.3，M1-D）。
//!
//! 能力三源（04 §1.4 终签口径）：
//! 1. mDNS TXT `caps_hint`/`voice`（经 `discovery::MdnsHint` 由上层注入后
//!    `merge_mdns_hints` 合并）；
//! 2. `/health`（lobby）与 `/api/health`（media）响应里的 `plugins` 清单；
//! 3. 版本对象（`/api/discover` 的 `version` 字段或 `/api/meta/version`）——
//!    低于 `MIN_SERVER_VERSION` 仅横幅提示，**不阻塞**（04 §3.3 原文口径）。
//!
//! 参考稿的 `capabilities` 数组口径**已作废**，不再消费（04 §3.3 表注）。
//!
//! 探测顺序（04 §3.3）：`/healthz` → `/api/health` → `/api/discover` →
//! `/api/meta/version`，逐级降级：任一成功即返回并标注 `source`；全部失败返回
//! **最后一次**错误的 `NetError`。`/v3/api-docs` 为调试期人工核对端点，客户端
//! 不消费。
//!
//! 独立 reqwest 客户端（connect/total 均 400ms，04 §2.4 发现与 healthz 探测口径），
//! **不经 ApiClient/DomainLimiter**——那是交互请求路径（§6.1/§6.5），发现探测要
//! 轻、快、可并发且不占用四队列配额。

use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::discovery::MdnsHint;
use crate::error::NetError;

/// 服务端最低版本口径（04 §3.3：低于→ `min_client_version_ok=false` + 横幅提示，
/// 不阻塞使用）。
pub const MIN_SERVER_VERSION: &str = "1.0.0";

/// 探测超时口径（04 §2.4 发现/healthz 探测：400ms）。
const PROBE_CONNECT_TIMEOUT: Duration = Duration::from_millis(400);
const PROBE_TOTAL_TIMEOUT: Duration = Duration::from_millis(400);

/// 能力来源（哪个探测端点提供了本次能力集；日志/提示页展示用）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CapabilitySource {
    /// `/api/discover`（media，Raw 平铺：`{service,version,api,storage}`）。
    Discover,
    /// `/healthz`（lobby 兜底存活）或 `/api/health`（media：`{status,plugins,…}`）。
    Health,
    /// `/api/meta/version`（lobby 版本对象）。
    MetaVersion,
}

impl CapabilitySource {
    pub fn label(self) -> &'static str {
        match self {
            CapabilitySource::Discover => "/api/discover",
            CapabilitySource::Health => "healthz/api-health",
            CapabilitySource::MetaVersion => "/api/meta/version",
        }
    }
}

/// 服务端能力集（三源合并后的唯一视图；04 §1.4）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Capabilities {
    /// 实测服务端版本（未探测到为 None，mDNS TXT 可经 `merge_mdns_hints` 补齐）。
    pub server_version: Option<String>,
    /// 版本门禁：false=低于 `MIN_SERVER_VERSION`（仅横幅，不阻塞；未知版本=true）。
    pub min_client_version_ok: bool,
    /// 能力清单：`/health`(`/api/health`) `plugins` 数组 ∪ mDNS TXT `caps_hint`。
    pub plugins: Vec<String>,
    /// 语音能力声明（mDNS TXT `voice` 或探测响应 `voice` 字段）。
    pub voice: Option<String>,
    /// 本次能力集的探测来源（`fetch_capabilities` 落值）。
    pub source: CapabilitySource,
}

impl Capabilities {
    /// 探测成功后的初始能力集（版本未知→门禁放行：横幅只在实测过低版本时出现）。
    pub fn new(source: CapabilitySource) -> Self {
        Capabilities {
            server_version: None,
            min_client_version_ok: true,
            plugins: Vec::new(),
            voice: None,
            source,
        }
    }

    /// 写入/刷新服务端版本并重算版本门禁（None=清空，恢复放行态）。
    pub fn set_version(&mut self, version: Option<String>) {
        self.server_version = version;
        self.min_client_version_ok = self.version_ok();
    }

    /// 版本门禁判定：未知版本视为通过（横幅仅在实测到过低版本时展示，04 §3.3）。
    pub fn version_ok(&self) -> bool {
        match &self.server_version {
            Some(v) => version_at_least(v, MIN_SERVER_VERSION),
            None => true,
        }
    }

    /// 是否需要展示「服务端版本过低」横幅（不阻塞；无版本不展示）。
    pub fn needs_version_banner(&self) -> bool {
        self.server_version.is_some() && !self.min_client_version_ok
    }
}

/// 版本比较：`actual` 是否 >= `minimum`（点分数字段逐段**数值**比较）。
///
/// 口径：按 `.` 分段逐段比较；缺省段按 0（`"1.0"`≡`"1.0.0"`）；**非数字段按 0**
/// （`"1.x.2"`→`[1,0,2]`，`"1.2.0-rc1"` 末段整体非数字→0）；空串=无字段=全零，
/// 故 `version_at_least("", "1.0.0")`=false、`version_at_least("1.0.0","")`=true
/// （无最低门槛视作放行）。
pub fn version_at_least(actual: &str, minimum: &str) -> bool {
    let a = version_fields(actual);
    let m = version_fields(minimum);
    for i in 0..a.len().max(m.len()) {
        let x = a.get(i).copied().unwrap_or(0);
        let y = m.get(i).copied().unwrap_or(0);
        if x != y {
            return x > y;
        }
    }
    true
}

/// 点分版本号 → 数值字段（非数字段按 0，见 `version_at_least` 口径）。
fn version_fields(v: &str) -> Vec<u64> {
    v.split('.')
        .map(|field| field.trim().parse::<u64>().unwrap_or(0))
        .collect()
}

/// 合并 mDNS TXT 能力提示进已探测到的能力集（04 §1.4 三源合一；纯函数、可单测）。
///
/// 合并策略（均有注释依据，冲突时可预期）：
/// - `plugins`：并集保序去重——`/health` 实测清单在前，TXT `caps_hint` 追加
///   （参考稿 capabilities 数组已作废，能力只认这两源）；
/// - `voice`：hint 有值即覆盖（TXT 广播是服务端主动声明的最新能力面），无值保留；
/// - `version`：**仅在未探测到时补齐**——`/health`、`/api/discover` 实测版本优先
///   于广播推测值；补齐后经 `set_version` 重算版本门禁与横幅态。
pub fn merge_mdns_hints(caps: &mut Capabilities, hint: &MdnsHint) {
    for cap in &hint.caps_hint {
        if !caps.plugins.iter().any(|x| x == cap) {
            caps.plugins.push(cap.clone());
        }
    }
    if hint.voice.is_some() {
        caps.voice = hint.voice.clone();
    }
    if caps.server_version.is_none() {
        caps.set_version(hint.version.clone());
    }
}

/// 从探测响应 JSON 提取能力字段（宽容键：`version`/`plugins`/`voice`，缺省不填；
/// 纯函数——四个探测端点共用，空响应体不会误清空已探测值）。
pub fn parse_probe_fields(value: &Value, caps: &mut Capabilities) {
    if let Some(v) = value.get("version").and_then(Value::as_str) {
        caps.set_version(Some(v.to_string()));
    }
    if let Some(list) = value.get("plugins").and_then(Value::as_array) {
        for plugin in list.iter().filter_map(Value::as_str) {
            if !caps.plugins.iter().any(|x| x == plugin) {
                caps.plugins.push(plugin.to_string());
            }
        }
    }
    if let Some(v) = value.get("voice").and_then(Value::as_str) {
        caps.voice = Some(v.to_string());
    }
}

/// 探测服务端能力（04 §3.3 降级链：/healthz → /api/health → /api/discover →
/// /api/meta/version）。
///
/// - 成功（HTTP 200 + 可解析 JSON object）：填充能力字段、标注 `source` 即返回；
/// - 各级失败（非 200 / JSON 解析失败 / 连接超时）：记最后一次错误并继续降级；
/// - 全部失败：返回最后一次错误的 `NetError`（含 HTTP 状态分类）。
///
/// 独立 400ms 客户端（connect+total），不占四队列配额、不经 ApiClient（§6.1/§6.5）。
pub async fn fetch_capabilities(base_url: &str) -> Result<Capabilities, NetError> {
    let base = crate::discovery::normalize_base_url(base_url).ok_or(NetError::Unreachable)?;
    let client = reqwest::Client::builder()
        .connect_timeout(PROBE_CONNECT_TIMEOUT)
        .timeout(PROBE_TOTAL_TIMEOUT)
        .build()
        .map_err(|_| NetError::Unreachable)?;
    let mut last_err = NetError::Unreachable;

    // 降级链（04 §3.3，顺序即优先级）：成功级返回；require_health=是否校验
    // status ∈ {up,ok}（health 语义两级要，Raw/版本平铺两级不要）。
    let probes: [(&str, CapabilitySource, bool); 4] = [
        // ① lobby `/healthz`：status:"UP",service 兜底发现+存活端点
        ("/healthz", CapabilitySource::Health, true),
        // ② media `/api/health`：status:"ok" + plugins 清单
        ("/api/health", CapabilitySource::Health, true),
        // ③ media `/api/discover`（Raw 平铺）：service/version/api/storage
        ("/api/discover", CapabilitySource::Discover, false),
        // ④ lobby `/api/meta/version`：版本对象（低于 MIN_SERVER_VERSION 仅横幅）
        ("/api/meta/version", CapabilitySource::MetaVersion, false),
    ];

    for (path, source, require_health) in probes {
        match probe_json(&client, &base, path).await {
            Ok(value) if !require_health || health_ok(&value) => {
                let caps = collect(value, source);
                tracing::debug!(base = %base, path, source = source.label(), "capability 探测成功");
                return Ok(caps);
            }
            // 200 但 status 非 up/ok：服务端自述不健康≈不可用，按 Unreachable 降级
            Ok(_) => last_err = NetError::Unreachable,
            Err(e) => last_err = e,
        }
    }

    Err(last_err)
}

/// 探针：GET 一个路径，要求 200 + JSON object（降级链的公共原子步骤）。
async fn probe_json(client: &reqwest::Client, base: &str, path: &str) -> Result<Value, NetError> {
    let response = client
        .get(format!("{base}{path}"))
        .send()
        .await
        .map_err(map_transport_err)?;
    let status = response.status();
    if !status.is_success() {
        return Err(crate::error::classify_status(status.as_u16()));
    }
    let value = response.json::<Value>().await.map_err(|e| {
        if e.is_decode() {
            NetError::Decode
        } else if e.is_timeout() {
            NetError::Timeout
        } else {
            NetError::Unreachable
        }
    })?;
    // 降级链只消费对象响应；数组/裸串按解码失败降级（服务端讲不清契约≈不可用）
    match value {
        Value::Object(_) => Ok(value),
        _ => Err(NetError::Decode),
    }
}

/// 传输层错误分类：超时→`Timeout`，连接失败/其他→`Unreachable`（04 §2.2 文案口径）。
fn map_transport_err(e: reqwest::Error) -> NetError {
    if e.is_timeout() {
        NetError::Timeout
    } else {
        NetError::Unreachable
    }
}

/// health 语义校验：必须是对象且 `status` ∈ {up, ok}（大小写不敏感；缺 status 视为
/// 不健康，降级到下一探测级）。
fn health_ok(value: &Value) -> bool {
    value
        .get("status")
        .and_then(Value::as_str)
        .is_some_and(|s| s.eq_ignore_ascii_case("up") || s.eq_ignore_ascii_case("ok"))
}

/// 探测成功 → 能力集（提取字段 + 标注 source；日志禁带 token/签名）。
fn collect(value: Value, source: CapabilitySource) -> Capabilities {
    let mut caps = Capabilities::new(source);
    parse_probe_fields(&value, &mut caps);
    tracing::debug!(source = source.label(), version = ?caps.server_version, plugins = caps.plugins.len(), "capability 探测成功");
    caps
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    // ---------- 纯函数：版本比较 ----------

    #[test]
    fn version_at_least_compares_field_wise_numerically() {
        // 逐段数值而非字典序：1.10.0 > 1.9.0（字典序下 "1.10.0" < "1.9.0"）
        assert!(version_at_least("1.2.0", "1.1.9"));
        assert!(version_at_least("1.10.0", "1.9.0"));
        assert!(!version_at_least("1.1.9", "1.2.0"));
        // 缺省段按 0：1.0 ≡ 1.0.0
        assert!(version_at_least("1.0", "1.0.0"));
        assert!(version_at_least("1.0.0", "1.0"));
        // 非数字段按 0：1.x.2 ≡ 1.0.2；1.2.0-rc1 末段非数字→0，与 1.2.0 同级
        assert!(version_at_least("1.x.2", "1.0.1"));
        assert!(!version_at_least("1.x.2", "1.0.3"));
        assert!(version_at_least("1.2.0-rc1", "1.2.0"));
        // 空串=无字段：无最低门槛放行，虚无版本判负
        assert!(version_at_least("1.0.0", ""));
        assert!(!version_at_least("", "1.0.0"));
        // 空串=无字段：双方皆零视为相等放行（0 >= 0）
        assert!(version_at_least("", ""));
    }

    #[test]
    fn version_gate_and_banner_follow_min_server_version() {
        let mut caps = Capabilities::new(CapabilitySource::Discover);
        // 未知版本默认放行、不报警横幅
        assert!(!caps.needs_version_banner());
        caps.set_version(Some("1.0.0".to_string()));
        assert!(caps.min_client_version_ok);
        assert!(!caps.needs_version_banner());
        caps.set_version(Some("0.9.5".to_string()));
        assert!(!caps.min_client_version_ok);
        assert!(caps.needs_version_banner());
        // 清空版本恢复放行态
        caps.set_version(None);
        assert!(caps.min_client_version_ok);
    }

    // ---------- 纯函数：合并 ----------

    #[test]
    fn merge_mdns_hints_unions_plugins_and_covers_voice() {
        let mut caps = Capabilities::new(CapabilitySource::Health);
        // 预置实测版本：验证「实测版本优先于 TXT 广播推测，不被覆盖」
        caps.set_version(Some("1.0.0".to_string()));
        caps.plugins = vec!["games".to_string(), "sync".to_string()];
        caps.voice = Some("local-tts".to_string());
        let hint = MdnsHint {
            version: Some("9.9.9".to_string()),
            caps_hint: vec!["sync".to_string(), "voice".to_string()],
            voice: Some("openai-tts".to_string()),
        };
        merge_mdns_hints(&mut caps, &hint);
        // 并集保序去重，实测清单在前
        assert_eq!(caps.plugins, vec!["games", "sync", "voice"]);
        // TXT 广播的 voice 覆盖已探测值
        assert_eq!(caps.voice.as_deref(), Some("openai-tts"));
        // 已探测到版本 → hint 的 9.9.9 不覆盖实测 1.0.0，门禁不重算
        assert_eq!(caps.server_version.as_deref(), Some("1.0.0"));
        assert!(caps.min_client_version_ok);
    }

    #[test]
    fn merge_mdns_hints_fills_version_only_when_absent_and_regates() {
        let mut caps = Capabilities::new(CapabilitySource::MetaVersion);
        let hint = MdnsHint {
            version: Some("0.9.0".to_string()),
            caps_hint: vec![],
            voice: None,
        };
        merge_mdns_hints(&mut caps, &hint);
        // 未探测到版本 → TXT 补齐并重算门禁：0.9.0 < 1.0.0 → 横幅态
        assert_eq!(caps.server_version.as_deref(), Some("0.9.0"));
        assert!(!caps.min_client_version_ok);
        // 无 voice 的 hint 不清空已探测值
        assert_eq!(caps.voice, None);
    }

    #[test]
    fn parse_probe_fields_reads_lenient_keys_without_clobber() {
        let mut caps = Capabilities::new(CapabilitySource::Health);
        parse_probe_fields(&json!({"version": "1.2.0"}), &mut caps);
        parse_probe_fields(&json!({"plugins": ["games", "sync"]}), &mut caps);
        parse_probe_fields(&json!({"voice": "openai-tts"}), &mut caps);
        // 缺键响应不清空已探测字段
        parse_probe_fields(&json!({"status": "ok"}), &mut caps);
        assert_eq!(caps.server_version.as_deref(), Some("1.2.0"));
        assert_eq!(caps.plugins, vec!["games", "sync"]);
        assert_eq!(caps.voice.as_deref(), Some("openai-tts"));
        assert!(caps.min_client_version_ok);
    }

    // ---------- 探测降级链（mockito 进程内） ----------

    #[tokio::test]
    async fn healthz_up_returns_health_source() {
        let mut server = mockito::Server::new_async().await;
        let _healthz = server
            .mock("GET", "/healthz")
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(r#"{"status":"UP","service":"hermitix-lobby"}"#)
            .create_async()
            .await;

        let caps = fetch_capabilities(&server.url())
            .await
            .expect("healthz 应成功");
        assert_eq!(caps.source, CapabilitySource::Health);
        assert_eq!(caps.server_version, None);
        assert!(caps.min_client_version_ok);
        assert!(caps.plugins.is_empty());
    }

    #[tokio::test]
    async fn healthz_down_falls_through_to_api_health_plugins() {
        let mut server = mockito::Server::new_async().await;
        let _healthz = server
            .mock("GET", "/healthz")
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(r#"{"status":"DOWN","service":"hermitix-lobby"}"#)
            .create_async()
            .await;
        let _api_health = server
            .mock("GET", "/api/health")
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(r#"{"status":"ok","readiness":"UP","plugins":["games","sync"]}"#)
            .create_async()
            .await;

        let caps = fetch_capabilities(&server.url())
            .await
            .expect("api/health 应成功");
        assert_eq!(caps.source, CapabilitySource::Health);
        assert_eq!(caps.plugins, vec!["games", "sync"]);

        // 三源合一：mDNS TXT caps_hint 并入实测清单并补 voice
        let hint = MdnsHint {
            version: None,
            caps_hint: vec!["sync".to_string(), "voice".to_string()],
            voice: Some("openai-tts".to_string()),
        };
        let mut caps = caps;
        merge_mdns_hints(&mut caps, &hint);
        assert_eq!(caps.plugins, vec!["games", "sync", "voice"]);
        assert_eq!(caps.voice.as_deref(), Some("openai-tts"));
    }

    #[tokio::test]
    async fn falls_back_to_discover_when_health_404() {
        let mut server = mockito::Server::new_async().await;
        // mock 句柄须保活至测试结束（drop 即从 server 注销，04 §2.1 mockito 口径）
        let mut mocks = Vec::new();
        for path in ["/healthz", "/api/health"] {
            mocks.push(
                server
                    .mock("GET", path)
                    .with_status(404)
                    .create_async()
                    .await,
            );
        }
        let _discover = server
            .mock("GET", "/api/discover")
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(
                r#"{"service":"hermitix","version":"1.2.0","api":"v1","storage":{"root":"/data"}}"#,
            )
            .create_async()
            .await;

        let caps = fetch_capabilities(&server.url())
            .await
            .expect("discover 应成功");
        assert_eq!(caps.source, CapabilitySource::Discover);
        assert_eq!(caps.server_version.as_deref(), Some("1.2.0"));
        assert!(caps.min_client_version_ok);
        assert!(!caps.needs_version_banner());
    }

    #[tokio::test]
    async fn meta_version_below_min_flags_banner_without_blocking() {
        let mut server = mockito::Server::new_async().await;
        let mut mocks = Vec::new();
        for path in ["/healthz", "/api/health", "/api/discover"] {
            mocks.push(
                server
                    .mock("GET", path)
                    .with_status(404)
                    .create_async()
                    .await,
            );
        }
        let _meta = server
            .mock("GET", "/api/meta/version")
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(r#"{"version":"0.9.5","minClientVersion":"1.0.0"}"#)
            .create_async()
            .await;

        let caps = fetch_capabilities(&server.url())
            .await
            .expect("meta/version 应成功");
        assert_eq!(caps.source, CapabilitySource::MetaVersion);
        assert_eq!(caps.server_version.as_deref(), Some("0.9.5"));
        assert!(!caps.min_client_version_ok);
        assert!(caps.needs_version_banner());
    }

    #[tokio::test]
    async fn all_probes_fail_return_last_error() {
        let mut server = mockito::Server::new_async().await;
        let mut mocks = Vec::new();
        for path in [
            "/healthz",
            "/api/health",
            "/api/discover",
            "/api/meta/version",
        ] {
            mocks.push(
                server
                    .mock("GET", path)
                    .with_status(500)
                    .create_async()
                    .await,
            );
        }
        let err = fetch_capabilities(&server.url())
            .await
            .expect_err("全失败应 Err");
        // 最后一次错误=/api/meta/version 的 500 → Internal（04 §2.2 分类）
        assert!(matches!(err, NetError::Internal(_)), "实际: {err:?}");
    }

    #[tokio::test]
    async fn empty_base_url_fails_without_network() {
        let err = fetch_capabilities("   ").await.expect_err("空地址应 Err");
        assert_eq!(err, NetError::Unreachable);
    }
}

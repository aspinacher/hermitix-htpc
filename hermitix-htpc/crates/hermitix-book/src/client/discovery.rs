//! discovery（M7-b：book client 层施工）：服务端候选管理薄化层。
//! 范本 music M6-b client/discovery.rs（经 learn M5-b / vision M4-b 同款闭环迁移）。
//!
//! 纪律 B1/B3：**禁 mdns-sd 直依赖**——本模块只消费 net 原语
//! （`net::discovery::server_from_manual_input/server_from_env/normalize_base_url/
//! pick_best/subnet_scan_plan` 与 `net::capability::fetch_capabilities`）；
//! mDNS 广播接线点在 net::discovery 的 `TODO(net-mdns)`，届时经 `add_mdns` 注入结果。
//!
//! 契约锚点（04 §6.4 发现与版本 / §3.3 能力协商；同 vision/learn/music 全域口径）：
//! - 发现只产出候选清单与状态机，**不自动切换已连接 base_url**——切换决策与「发现
//!   新服务端」页提示均在上层；本模块 `select` 即上层显式切换的唯一入口。
//! - 健康探测经 `net::capability::fetch_capabilities`（四级降级链 /healthz→/api/health
//!   →/api/discover→/api/meta/version，400ms 轻探针，**不经 ApiClient/四队列**）：
//!   book 无自有健康端点，链内全域端点已覆盖，域层不自造 GET 探针。
//! - 去重：同 base_url 合并（版本/能力/voice 补齐；source 取先到者——Manual/Env
//!   先于 SubnetScan 录入时天然保住更可信来源）。
//! - 择优：`net::discovery::pick_best`（版本新者 → 来源可信度 mDNS>手动≈Env>子网扫描
//!   → discovered_at 新者 → URL 字典序）；**只是建议，不切换 current**。

use hermitix_net::{
    capability::{self, Capabilities},
    discovery as net_discovery,
};

pub use hermitix_net::discovery::{DiscoveredServer, DiscoverySource};

use super::{net_to_book, BookError};

/// 候选管理（04 §6.4 状态机的 book 薄化持壳）：候选清单 + 当前选中 base_url。
/// 并发语义由调用方保证（设置页 UI 单线程装配；net 侧并发由 ApiClient 自管）。
#[derive(Debug, Default)]
pub struct CandidateStore {
    candidates: Vec<DiscoveredServer>,
    /// 当前选中 base_url（None=未选；仅当候选已知才允许 select）。
    current: Option<String>,
}

impl CandidateStore {
    /// 空候选集。
    pub fn new() -> Self {
        CandidateStore {
            candidates: Vec::new(),
            current: None,
        }
    }

    /// 从 `HERMIT_SERVER` 环境变量播种候选（未设置/空值→空集；不置 current）。
    pub fn from_env() -> Self {
        let mut store = CandidateStore::new();
        store.add_env();
        store
    }

    /// 手工新增候选（`server_from_manual_input` 归一；source=Manual）。
    /// 无法解析 → Validation（不静默丢输入）；同 base_url 已存在 → 合并补齐（幂等）。
    pub fn add_manual(&mut self, raw: &str) -> Result<&DiscoveredServer, BookError> {
        let server = net_discovery::server_from_manual_input(raw)
            .ok_or_else(|| BookError::Validation(format!("服务端地址无法解析: {raw}")))?;
        Ok(self.upsert(server))
    }

    /// 环境变量候选（`server_from_env`；source=Env）。返回是否新增/合并了候选。
    pub fn add_env(&mut self) -> bool {
        match net_discovery::server_from_env() {
            Some(server) => {
                self.upsert(server);
                true
            }
            None => false,
        }
    }

    /// 注入 mDNS 广播候选（net::discovery `TODO(net-mdns)` 接线后的唯一入口；
    /// 本层不依赖 mdns-sd，只消费其结果，source 须为 Mdns）。
    pub fn add_mdns(&mut self, server: DiscoveredServer) -> &DiscoveredServer {
        debug_assert_eq!(server.source, DiscoverySource::Mdns);
        self.upsert(server)
    }

    /// 子网扫描兜底批量注入（地址清单由 `net::discovery::subnet_scan_plan` 产出，
    /// TCP 探测执行在设置页发现流程；本层只收编结果）。
    pub fn add_scanned(&mut self, servers: Vec<DiscoveredServer>) {
        for server in servers {
            self.upsert(server);
        }
    }

    /// 候选插入/合并（同 base_url 去重：source 保留先到者；version/caps_hint/voice
    /// 缺项才由新候选补齐，不清已探测值。
    fn upsert(&mut self, server: DiscoveredServer) -> &DiscoveredServer {
        // 先定位下标（不可变借用随即结束），再原地合并——避开「返回引用 + 后续 push」
        // 的借用冲突（E0499/E0502）。
        if let Some(index) = self
            .candidates
            .iter()
            .position(|candidate| candidate.base_url == server.base_url)
        {
            let existing = &mut self.candidates[index];
            if existing.version.is_none() {
                existing.version = server.version;
            }
            for cap in server.caps_hint {
                if !existing.caps_hint.contains(&cap) {
                    existing.caps_hint.push(cap);
                }
            }
            if existing.voice.is_none() {
                existing.voice = server.voice;
            }
            return existing;
        }
        self.candidates.push(server);
        let last = self.candidates.len() - 1;
        &self.candidates[last]
    }

    /// 候选清单（插入序）。
    pub fn candidates(&self) -> &[DiscoveredServer] {
        &self.candidates
    }

    /// 当前选中 base_url。
    pub fn current(&self) -> Option<&str> {
        self.current.as_deref()
    }

    /// 显式切换（04 §6.4：切换决策在上层）；目标必须是已知候选，否则拒绝。
    pub fn select(&mut self, base_url: &str) -> bool {
        if self
            .candidates
            .iter()
            .any(|candidate| candidate.base_url == base_url)
        {
            self.current = Some(base_url.to_string());
            true
        } else {
            false
        }
    }

    /// 择优建议（`net::discovery::pick_best`；仅建议，**不切换 current**）。
    pub fn pick_best(&self) -> Option<&DiscoveredServer> {
        net_discovery::pick_best(&self.candidates)
    }

    /// 健康探测（net::capability 四级降级链，04 §3.3；400ms 轻探针不经 ApiClient）。
    /// base_url 无法归一 → `Internal("无法连接服务端")`（net_to_book 口径，不发请求）。
    pub async fn probe(base_url: &str) -> Result<Capabilities, BookError> {
        capability::fetch_capabilities(base_url)
            .await
            .map_err(net_to_book)
    }

    /// 探测并回填候选（version/plugins/voice 缺项才补；探测失败不影响候选存在性，
    /// 错误由调用方降级展示）。
    pub async fn probe_and_enrich(&mut self, base_url: &str) -> Result<Capabilities, BookError> {
        let caps = Self::probe(base_url).await?;
        if let Some(existing) = self
            .candidates
            .iter_mut()
            .find(|candidate| candidate.base_url == base_url)
        {
            if existing.version.is_none() {
                existing.version = caps.server_version.clone();
            }
            for plugin in &caps.plugins {
                if !existing.caps_hint.contains(plugin) {
                    existing.caps_hint.push(plugin.clone());
                }
            }
            if existing.voice.is_none() {
                existing.voice = caps.voice.clone();
            }
        }
        Ok(caps)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 环境变量取值解析（server_from_env_value 纯函数：归一 + source=Env）。
    #[test]
    fn env_value_parses_and_carries_source() {
        let server = net_discovery::server_from_env_value("nas").expect("env 可解析");
        assert_eq!(server.source, DiscoverySource::Env);
        assert_eq!(server.base_url, "http://nas:47850", "B-11 默认端口");
        for bad in ["   ", ":::", ""] {
            assert!(
                net_discovery::server_from_env_value(bad).is_none(),
                "{bad:?} 应无法解析"
            );
        }
    }

    /// 手工新增：归一 + 同 base_url 不同写法去重（幂等）。
    #[test]
    fn manual_add_normalizes_and_dedupes() {
        let mut store = CandidateStore::new();
        store.add_manual("192.168.1.10").expect("manual");
        store
            .add_manual("http://192.168.1.10:47850/")
            .expect("manual 重复项");
        assert_eq!(store.candidates().len(), 1, "同 base_url 应去重");
        assert_eq!(store.candidates()[0].base_url, "http://192.168.1.10:47850");
        assert_eq!(store.candidates()[0].source, DiscoverySource::Manual);
        assert!(store.current().is_none(), "新增不隐式选中");
    }

    /// 坏地址报 Validation，不静默丢弃也不入候选。
    #[test]
    fn manual_add_rejects_garbage() {
        let mut store = CandidateStore::new();
        let err = store.add_manual(":::").expect_err("坏地址");
        assert!(
            matches!(err, BookError::Validation(ref m) if m.contains("无法解析")),
            "实际: {err:?}"
        );
        assert!(store.candidates().is_empty());
    }

    /// mDNS 注入合并：同 base_url 补 version/caps_hint，不清已探测值、source 保先到者。
    #[test]
    fn mdns_upsert_fills_missing_fields() {
        let mut store = CandidateStore::new();
        store.add_manual("10.0.0.5").expect("manual");
        let hint = net_discovery::MdnsHint {
            version: Some("1.2.0".to_string()),
            caps_hint: vec!["book".to_string(), "media".to_string()],
            voice: None,
        };
        store.add_mdns(net_discovery::DiscoveredServer::from_mdns(
            "http://10.0.0.5:47850",
            &hint,
        ));
        assert_eq!(store.candidates().len(), 1, "同 base_url 合并而非新增");
        let candidate = &store.candidates()[0];
        assert_eq!(candidate.version.as_deref(), Some("1.2.0"), "缺项才补");
        assert_eq!(candidate.caps_hint, vec!["book", "media"]);
        assert_eq!(candidate.source, DiscoverySource::Manual, "source 保先到者");
    }

    /// 择优：版本/来源可信度口径 + 只建议不切换。
    #[test]
    fn pick_best_prefers_mdns_and_does_not_switch() {
        let mut store = CandidateStore::new();
        store.add_manual("10.0.0.1").expect("m");
        store.add_scanned(vec![net_discovery::DiscoveredServer::new(
            "http://10.0.0.9:47850",
            DiscoverySource::SubnetScan,
        )]);
        let hint = net_discovery::MdnsHint {
            version: None,
            caps_hint: Vec::new(),
            voice: None,
        };
        store.add_mdns(net_discovery::DiscoveredServer::from_mdns(
            "http://10.0.0.5:47850",
            &hint,
        ));
        let best = store.pick_best().expect("best");
        assert_eq!(best.base_url, "http://10.0.0.5:47850");
        assert_eq!(best.source, DiscoverySource::Mdns);
        assert!(store.current().is_none(), "择优只是建议，不切换 current");
    }

    /// 择优版本优先于来源：1.10.0（手动）压过无版本 mDNS（逐段数值比较）。
    #[test]
    fn pick_best_version_beats_source_rank() {
        let mut store = CandidateStore::new();
        store.add_manual("10.0.0.1:8080").expect("m");
        let mut versioned =
            net_discovery::DiscoveredServer::new("http://10.0.0.1:8080", DiscoverySource::Manual);
        versioned.version = Some("1.10.0".to_string());
        store.add_scanned(vec![versioned.clone()]);
        let hint = net_discovery::MdnsHint {
            version: None,
            caps_hint: Vec::new(),
            voice: None,
        };
        store.add_mdns(net_discovery::DiscoveredServer::from_mdns(
            "http://10.0.0.5:47850",
            &hint,
        ));
        assert_eq!(
            store.pick_best().map(|s| s.base_url.as_str()),
            Some("http://10.0.0.1:8080"),
            "1.10.0 应胜无版本候选"
        );
    }

    /// 切换：仅已知候选可选中；未知目标拒绝且不动 current。
    #[test]
    fn select_requires_known_candidate() {
        let mut store = CandidateStore::new();
        store.add_manual("192.168.1.10").expect("m");
        assert!(!store.select("http://unknown:47850"), "未知候选不得选");
        assert!(store.current().is_none());
        assert!(store.select("http://192.168.1.10:47850"));
        assert_eq!(store.current(), Some("http://192.168.1.10:47850"));
    }

    /// 探测坏地址：normalize 阶段即失败（Unreachable→Internal），零网络。
    #[tokio::test]
    async fn probe_rejects_unparseable_base_without_network() {
        let err = CandidateStore::probe("   ").await.expect_err("坏地址");
        assert!(
            matches!(err, BookError::Internal(ref m) if m == "无法连接服务端"),
            "实际: {err:?}"
        );
    }

    /// 批量注入保插入序 + add_scanned 与 manual 混编去重（候选清单=录入序）。
    #[test]
    fn add_scanned_keeps_insertion_order_and_dedupes() {
        let mut store = CandidateStore::new();
        store.add_manual("10.0.0.1").expect("m");
        store.add_scanned(vec![
            net_discovery::DiscoveredServer::new(
                "http://10.0.0.2:47850",
                DiscoverySource::SubnetScan,
            ),
            net_discovery::DiscoveredServer::new(
                "http://10.0.0.1:47850",
                DiscoverySource::SubnetScan,
            ),
        ]);
        let urls: Vec<&str> = store
            .candidates()
            .iter()
            .map(|c| c.base_url.as_str())
            .collect();
        assert_eq!(
            urls,
            vec!["http://10.0.0.1:47850", "http://10.0.0.2:47850"],
            "插入序 + 同 base_url 合并"
        );
        assert_eq!(store.candidates().len(), 2);
    }

    /// learn/vision/music 同族口径的探测增强空转（候选不存在时只回 caps，不动清单）：
    /// 以防 probe_and_enrich 对未知 base_url 误插候选。
    #[tokio::test]
    async fn probe_and_enrich_unknown_base_leaves_candidates_untouched() {
        let mut store = CandidateStore::new();
        store.add_manual("10.0.0.1").expect("m");
        // 探测 127.0.0.1:47850：无监听时 Unreachable（Internal 语义），候选清单不变。
        let result = store.probe_and_enrich("http://127.0.0.1:47850").await;
        if let Ok(caps) = result {
            // 若本机恰好有监听者：不得把未知 base_url 补进候选清单
            assert!(
                store
                    .candidates()
                    .iter()
                    .all(|c| c.base_url != "http://127.0.0.1:47850"),
                "探测不得新增候选: {}",
                caps.server_version.clone().unwrap_or_default()
            );
        }
        assert_eq!(store.candidates().len(), 1, "候选清单保持原样");
        assert_eq!(store.candidates()[0].base_url, "http://10.0.0.1:47850");
    }
}

//! 媒体存储状态区（2026-12-04 真机反馈落地）：设置页「存储与媒体源」卡。
//!
//! 裁决（反硬编码 + 职责边界）：对象存储桶/端点/密钥的**配置权在服务端**
//! （compose：rustfs/minio + bucket hermitix-media，plugin 配置节持有），客户端
//! Profile 无对应键（core Config 零存储项）——本区不是假编辑器，而是**服务端
//! 声明的真实存储后端只读状态**：数据源=平台 `/health` 快照
//! （net `platform_health::probe`，公开端点无需登录态），域行从五域 checks 段
//! 派生。未配置服务端地址/探测失败 = 显式失败（无本地兜底默认值，禁假功能）。

use std::rc::Rc;

use gtk4::prelude::*;
use libadwaita::prelude::*;
use serde_json::Value;

use hermitix_net::platform_health::{PlatformCheck, PlatformHealth};

/// 域显示名映射（check id → 侧栏同款四域词汇；不在表中的 check 不进媒体源行——
/// 平台级组件（cache/config/audit/data）不进媒体语义区，防列表泛化）。
const DOMAIN_LABELS: &[(&str, &str)] = &[
    ("media", "视频"),
    ("music", "音乐"),
    ("vision", "图片"),
    ("book", "书籍"),
    ("docs", "文档"),
];

/// 条目计数键候选（服务端各域自呈键不同，按序探测取首个命中；域特化键优先）。
const ITEM_KEYS: &[&str] = &["videos", "photos", "tracks", "books", "documents", "items"];

/// 单域媒体源状态行（服务端 /health checks 段派生）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StorageDomainStatus {
    /// 域显示名（视频/音乐/图片/书籍/文档）。
    pub domain: String,
    /// 条目数（videos/photos/… 域自呈键）。
    pub items: Option<u64>,
    /// 存储后端端点（storageEndpoint；缺失=域未接对象存储）。
    pub endpoint: Option<String>,
    /// 存储降级标记（storageDegraded 或 check state != UP）。
    pub degraded: bool,
}

impl StorageDomainStatus {
    /// 从平台健康快照的域 check 派生状态行。
    pub fn from_check(domain: &str, check: &PlatformCheck) -> Self {
        let metrics = &check.metrics;
        let items = ITEM_KEYS
            .iter()
            .find_map(|key| metrics.get(*key).and_then(Value::as_u64));
        let endpoint = metrics
            .get("storageEndpoint")
            .and_then(Value::as_str)
            .map(str::to_string);
        StorageDomainStatus {
            domain: domain.to_string(),
            items,
            endpoint,
            degraded: metrics
                .get("storageDegraded")
                .and_then(Value::as_bool)
                .unwrap_or(false)
                || check.state != "UP",
        }
    }

    /// 行副标题（单一口径，UI/测试共源）：降级显式标记。
    pub fn subtitle(&self) -> String {
        match (&self.endpoint, self.items) {
            (Some(endpoint), Some(count)) if self.degraded => {
                format!("{endpoint} · {count} 项 · 存储降级")
            }
            (Some(endpoint), Some(count)) => format!("{endpoint} · {count} 项"),
            (Some(endpoint), None) if self.degraded => format!("{endpoint} · 存储降级"),
            (Some(endpoint), None) => endpoint.clone(),
            (None, _) if self.degraded => "存储通信降级（后端端点缺失）".to_string(),
            (None, _) => "未配置对象存储（后端未声明）".to_string(),
        }
    }
}

/// 状态区上下文：app 注入探测执行器（None=网络探测未激活，显式未启用）。
#[derive(Clone)]
pub struct StorageStatusContext {
    /// 平台健康探测（GET /health 快照；Err 携人类可读文案）。
    pub on_probe: Option<Rc<dyn Fn() -> Result<PlatformHealth, String>>>,
}

#[derive(Clone)]
pub struct StorageStatusSection {
    pub(crate) page: libadwaita::PreferencesGroup,
    pub(crate) summary: libadwaita::ActionRow,
    pub(crate) rows: libadwaita::PreferencesGroup,
    pub(crate) probe_button: gtk4::Button,
    pub(crate) feedback: gtk4::Label,
    pub(crate) context: StorageStatusContext,
}

impl StorageStatusSection {
    pub fn build(context: &StorageStatusContext) -> Self {
        let page = libadwaita::PreferencesGroup::builder()
            .title("存储与媒体源")
            .description("服务端声明的对象存储后端（只读）。桶/端点/密钥的配置在服务端，变更请调整服务端 compose 后重启")
            .build();

        let summary = libadwaita::ActionRow::builder()
            .title("当前存储后端")
            .subtitle("加载中…（登录态自动探测）")
            .build();

        let rows = libadwaita::PreferencesGroup::builder()
            .title("各域媒体源")
            .build();

        let feedback = gtk4::Label::new(Some("尚未探测"));
        feedback.set_halign(gtk4::Align::Start);
        feedback.add_css_class("hermitix-hint");

        let probe_button = gtk4::Button::with_label("重新探测");
        probe_button.add_css_class("hermitix-btn-ghost");
        probe_button.set_valign(gtk4::Align::Center);

        // adw 行须收容于 PreferencesGroup；按钮入行尾。
        let row = libadwaita::ActionRow::builder()
            .title("探测")
            .subtitle("从服务端 /health 读回各域存储后端与条目数")
            .build();
        row.add_suffix(&probe_button);

        page.add(&summary);
        page.add(&row);
        page.add(&rows);
        page.add(&feedback);

        Self {
            page,
            summary,
            rows,
            probe_button,
            feedback,
            context: context.clone(),
        }
    }

    /// 探测按钮接线（build 之后调用：闭包持页令牌）。
    pub fn wire(&self) {
        let section = self.clone();
        self.probe_button.connect_clicked(move |_| {
            section.run_probe();
        });
    }

    /// 执行一轮探测并渲染（登录成功后由壳层调用同一收口）。
    pub fn run_probe(&self) {
        let section = self.clone();
        section.feedback.set_text("探测中…");
        let result = match &section.context.on_probe {
            Some(probe) => probe(),
            None => Err("当前渠道未激活网络探测（需配置服务端地址），存储状态不可用".to_string()),
        };
        match result {
            Ok(health) => section.render_health(&health),
            Err(error) => {
                section.summary.set_subtitle("探测失败");
                section
                    .feedback
                    .set_text(&format!("存储状态探测失败：{error}"));
            }
        }
    }

    /// 从平台健康快照渲染：摘要=后端端点集合；行=五域媒体源。
    pub fn render_health(&self, health: &PlatformHealth) {
        let statuses = domain_statuses(health);
        let endpoints: Vec<String> = {
            let mut collected: Vec<String> = statuses
                .iter()
                .filter_map(|status| status.endpoint.clone())
                .collect();
            collected.sort();
            collected.dedup();
            collected
        };
        let summary = match endpoints.as_slice() {
            [] => "服务端未声明对象存储端点".to_string(),
            [single] => format!("{single}（各域共享）"),
            [first, .., _] => format!("{first} 等 {} 个后端", endpoints.len()),
        };
        let platform = if health.is_up() {
            "服务端就绪"
        } else {
            "服务端未就绪"
        };
        self.summary
            .set_subtitle(&format!("{summary} · {platform} · {} 域", statuses.len()));
        // 行重建（PreferencesGroup 无 remove_all）。
        let mut child = self.rows.first_child();
        while let Some(widget) = child {
            let next = widget.next_sibling();
            self.rows.remove(&widget);
            child = next;
        }
        for status in &statuses {
            let row = libadwaita::ActionRow::builder()
                .title(status.domain.clone())
                .subtitle(status.subtitle())
                .build();
            self.rows.add(&row);
        }
        let degraded: Vec<&StorageDomainStatus> =
            statuses.iter().filter(|status| status.degraded).collect();
        let degraded_line = if degraded.is_empty() {
            "存储后端就绪（只读）".to_string()
        } else {
            format!(
                "存储降级域：{}——服务端 S3 通信异常，媒体条目可能不完整",
                degraded
                    .iter()
                    .map(|status| status.domain.clone())
                    .collect::<Vec<_>>()
                    .join("、")
            )
        };
        self.feedback.set_text(&degraded_line);
    }

    /// 冒烟断言：摘要行副标题。
    pub fn summary_subtitle(&self) -> String {
        self.summary.subtitle().unwrap_or_default().to_string()
    }

    /// 冒烟断言：反馈行文案。
    pub fn feedback_text(&self) -> String {
        self.feedback.text().to_string()
    }

    /// 冒烟断言：域状态行数。
    pub fn row_count(&self) -> usize {
        // adw PreferencesGroup 内部 ListBox 计数（边走边数，禁依赖私有 API）。
        let mut count = 0usize;
        let mut child = self.rows.first_child();
        while let Some(widget) = child {
            count += 1;
            child = widget.next_sibling();
        }
        count
    }

    /// 冒烟钩子：按探测快照直接驱动渲染（不经执行器）。
    pub fn inject_statuses(&self, health: &PlatformHealth) {
        self.render_health(health);
    }
}

/// 平台健康快照 → 五域媒体源状态行（非媒体域 check 不进）。
pub fn domain_statuses(health: &PlatformHealth) -> Vec<StorageDomainStatus> {
    DOMAIN_LABELS
        .iter()
        .filter_map(|(id, label)| {
            health
                .checks
                .get(*id)
                .map(|check| StorageDomainStatus::from_check(label, check))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn health(json: &str) -> PlatformHealth {
        serde_json::from_str(json).expect("应可解析")
    }

    #[test]
    fn subtitle_reports_endpoint_and_items() {
        let status = StorageDomainStatus {
            domain: "视频".into(),
            items: Some(12),
            endpoint: Some("http://rustfs:9000".into()),
            degraded: false,
        };
        assert_eq!(status.subtitle(), "http://rustfs:9000 · 12 项");
    }

    #[test]
    fn subtitle_marks_degraded_leaning_state() {
        let mut status = StorageDomainStatus {
            domain: "视频".into(),
            items: Some(12),
            endpoint: Some("http://rustfs:9000".into()),
            degraded: false,
        };
        status.degraded = true;
        assert_eq!(status.subtitle(), "http://rustfs:9000 · 12 项 · 存储降级");
    }

    #[test]
    fn subtitle_without_endpoint_is_explicit_not_configured() {
        let mut status = StorageDomainStatus {
            domain: "视频".into(),
            items: None,
            endpoint: None,
            degraded: false,
        };
        assert_eq!(status.subtitle(), "未配置对象存储（后端未声明）");
        status.degraded = true;
        assert_eq!(status.subtitle(), "存储通信降级（后端端点缺失）");
    }

    #[test]
    fn domain_statuses_map_check_ids_to_labels_and_skip_platform_checks() {
        let snapshot = health(
            r#"{
                "status": "UP",
                "checks": {
                    "media": {"state":"UP","metrics":{"storageEndpoint":"http://rustfs:9000","videos":7,"storageDegraded":false}},
                    "music": {"state":"UP","metrics":{"storageEndpoint":"http://rustfs:9000","tracks":31}},
                    "vision": {"state":"UP","metrics":{"photos":9}},
                    "book": {"state":"DOWN","metrics":{"books":2,"storageDegraded":true}},
                    "docs": {"state":"UP","metrics":{"documents":4}},
                    "cache": {"state":"UP","metrics":{"available":true}},
                    "data": {"state":"UP","metrics":{"total":10}}
                }
            }"#,
        );
        let statuses = domain_statuses(&snapshot);
        assert_eq!(statuses.len(), 5, "只映射五域；平台组件 check 不进");
        let map: BTreeMap<String, StorageDomainStatus> = statuses
            .into_iter()
            .map(|status| (status.domain.clone(), status))
            .collect();
        assert_eq!(map["视频"].endpoint.as_deref(), Some("http://rustfs:9000"));
        assert_eq!(map["视频"].items, Some(7));
        assert!(!map["音乐"].degraded && map["音乐"].items == Some(31));
        // vision：无 storageEndpoint → 行标注未配置（不是默认值兜底）。
        assert_eq!(map["图片"].endpoint, None);
        assert_eq!(map["图片"].items, Some(9));
        // book：storageDegraded 或 state DOWN → 降级。
        assert!(map["书籍"].degraded);
        assert_eq!(map["文档"].items, Some(4));
    }

    #[test]
    fn items_probe_order_prefers_domain_specific_key() {
        // media 域同时发 videos 与 items → videos 优先（域特化键顺序即优先级）。
        let snapshot = health(
            r#"{"status":"UP","checks":{"media":{"state":"UP","metrics":{"videos":3,"items":99}}}}"#,
        );
        let statuses = domain_statuses(&snapshot);
        assert_eq!(statuses.len(), 1);
        assert_eq!(statuses[0].items, Some(3));
    }

    #[test]
    fn down_check_marks_domain_degraded_even_without_flag() {
        let snapshot = health(
            r#"{"status":"UP","checks":{"media":{"state":"DOWN","metrics":{"storageEndpoint":"http://rustfs:9000"}}}}"#,
        );
        let statuses = domain_statuses(&snapshot);
        assert!(statuses[0].degraded, "state!=UP 即降级（服务端已失衡）");
    }
}

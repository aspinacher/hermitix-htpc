//! 服务端设置区（任务 B-1：可手动配置服务端地址；04 §6.4 发现口径。
//! B-2b 弹窗页内化：原 PreferencesWindow 第二页改为设置页内嵌区块）。
//!
//! 契约口径（04 §6.4 / 用户任务 B 第一项）：
//! - 手动地址唯一落点：`[network] server_url`（core config，按 Profile 持久化）；
//!   保存操作为**规范化后**落盘（`normalize_base_url`），空值=清除该键。
//! - 只产生候选与反馈，**不自动切换连接**（04 §6.4 第 5 条：切换决策在上层）；
//!   「测试连接」仅传输层连通性（400ms TCP 探测，`discovery::probe_base_url`）。
//! - 局域网发现候选（mDNS/子网扫描）随发现执行器批次汇入同一列表；本模块先落地
//!   手动入口 + 候选渲染（来源/版本），B-3 起候选项由 app 注入（现为环境变量兜底）。
//!
//! 依赖豁免（R3 `UI_PATH_TARGETS=[CORE, NET]`）：ui 可 path 依赖 net；本模块只消费
//! `discovery` 纯函数（normalize/候选类型），零网络执行、零 GTK 之外副作用。

use std::rc::Rc;

use gtk4::prelude::*;
use libadwaita as adw;
use libadwaita::prelude::*;

use hermitix_net::discovery::{normalize_base_url, DiscoveredServer};

/// 保存回调（app 注入，落 ConfigStore）：Some=规范化地址，None=清除该键。
pub type SaveServerFn = Rc<dyn Fn(Option<String>) -> Result<(), String>>;
/// 测试连接回调（app 注入，走 net 探测）：入参已规范化；Ok=成功说明，Err=失败原因。
pub type ProbeServerFn = Rc<dyn Fn(&str) -> Result<String, String>>;

/// 服务端设置上下文（app 组装层注入；UI 只做呈现与反馈，不持有配置存储）。
///
/// Clone 供 `connect_activate` 型 Fn 闭包重复消费（激活一次构一次设置窗；
/// 句柄均为 Rc 克隆，零深拷贝成本）。
#[derive(Clone)]
pub struct ServerSettingsContext {
    /// 当前 Profile 已配置的服务端地址（入口框初值）。
    pub server_url: Option<String>,
    /// 局域网发现候选（B-3 起注入 mDNS/子网扫描结果；本批含环境变量兜底）。
    pub candidates: Vec<DiscoveredServer>,
    pub on_save: SaveServerFn,
    pub on_probe: ProbeServerFn,
}

/// 输入框实时预览文案（纯函数）：规范化成功→「将保存为 …」；空→未配置说明；
/// 非法→格式提示。UI 零业务判断的展示层口径。
pub fn preview_text(raw: &str) -> String {
    match normalize_base_url(raw) {
        Some(normalized) => format!("将保存为 {normalized}"),
        None if raw.trim().is_empty() => "未配置服务端地址（保存空值=清除）".to_string(),
        None => "地址无法解析，须形如 192.168.1.10 或 http://nas:47850".to_string(),
    }
}

/// 候选副标题文案（纯函数）：来源 + 版本 + 能力提示。
pub fn candidate_subtitle(candidate: &DiscoveredServer) -> String {
    let version = candidate
        .version
        .as_deref()
        .map(|version| format!("版本 {version}"))
        .unwrap_or_else(|| "版本未知".to_string());
    let caps = if candidate.caps_hint.is_empty() {
        String::new()
    } else {
        format!(" · 能力 {}", candidate.caps_hint.join("/"))
    };
    format!("来源：{}{version}{caps}", candidate.source)
}

/// 保存动作（入口点击/Entry 回车共用）：规范化→落盘→状态行反馈。
fn save_from_entry(url_entry: &adw::EntryRow, status_row: &adw::ActionRow, save: &SaveServerFn) {
    let raw = url_entry.text().to_string();
    match normalize_base_url(&raw) {
        Some(normalized) => {
            url_entry.set_text(&normalized);
            match save(Some(normalized.clone())) {
                Ok(()) => status_row.set_subtitle(&format!("已保存：{normalized}")),
                Err(error) => status_row.set_subtitle(&format!("保存失败：{error}")),
            }
        }
        None if raw.trim().is_empty() => match save(None) {
            Ok(()) => status_row.set_subtitle("已清除服务端地址（未配置）"),
            Err(error) => status_row.set_subtitle(&format!("清除失败：{error}")),
        },
        None => status_row
            .set_subtitle("地址无法解析，未保存（须形如 192.168.1.10 或 http://nas:47850）"),
    }
}

/// 服务端设置区（B-2b：设置页内嵌区块；框 + 两组 adw 行，随设置页入栈）。
///
/// Clone 为指针级克隆（GTK 封装类型语义），供壳层持有与冒烟驱动。
#[derive(Clone)]
pub struct ServerSettingsPage {
    /// 区块根（入设置页分区卡）。
    pub page: gtk4::Box,
    pub(crate) url_entry: adw::EntryRow,
    status_row: adw::ActionRow,
    save_button: gtk4::Button,
    test_button: gtk4::Button,
}

impl ServerSettingsPage {
    pub fn build(context: &ServerSettingsContext) -> Self {
        let page = gtk4::Box::new(gtk4::Orientation::Vertical, 12);
        page.add_css_class("hermitix-server-page");

        let address_group = adw::PreferencesGroup::builder()
            .title("服务端地址")
            .description("手动输入地址，保存到当前 Profile（[network] server_url）；不自动切换连接")
            .build();

        let url_entry = adw::EntryRow::builder()
            .title("服务端地址")
            .show_apply_button(true)
            .build();
        if let Some(current) = &context.server_url {
            url_entry.set_text(current);
        }

        let status_row = adw::ActionRow::builder()
            .title("连接状态")
            .subtitle(preview_text(
                context.server_url.as_deref().unwrap_or_default(),
            ))
            .build();

        // 预览随输入实时刷新（Editable::changed 单一收口）
        let status_for_changed = status_row.clone();
        url_entry.connect_changed(move |entry| {
            status_for_changed.set_subtitle(&preview_text(&entry.text()));
        });

        // 按钮排：保存（主动作）/ 测试连接 / 清除
        let buttons = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
        buttons.set_valign(gtk4::Align::Center);
        let save_button = gtk4::Button::with_label("保存");
        save_button.add_css_class("hermitix-btn");
        let test_button = gtk4::Button::with_label("测试连接");
        test_button.add_css_class("hermitix-btn-ghost");
        let clear_button = gtk4::Button::with_label("清除");
        clear_button.add_css_class("hermitix-btn-ghost");
        buttons.append(&save_button);
        buttons.append(&test_button);
        buttons.append(&clear_button);

        let action_row = adw::ActionRow::builder().title("操作").build();
        action_row.add_suffix(&buttons);
        address_group.add(&url_entry);
        address_group.add(&status_row);
        address_group.add(&action_row);

        // 保存：按钮 + Entry 回车（apply）共用同一收敛函数。
        let save = context.on_save.clone();
        let url_for_save = url_entry.clone();
        let status_for_save = status_row.clone();
        save_button.connect_clicked(move |_| {
            save_from_entry(&url_for_save, &status_for_save, &save);
        });
        let url_for_apply = url_entry.clone();
        let status_for_apply = status_row.clone();
        let save_for_apply = context.on_save.clone();
        url_entry.connect_apply(move |_| {
            save_from_entry(&url_for_apply, &status_for_apply, &save_for_apply);
        });

        // 测试连接：已规范地址 → app 注入探测（同步、400ms 量级），结果回落状态行。
        let probe = context.on_probe.clone();
        let url_for_probe = url_entry.clone();
        let status_for_probe = status_row.clone();
        test_button.connect_clicked(move |_| {
            let raw = url_for_probe.text().to_string();
            match normalize_base_url(&raw) {
                Some(normalized) => {
                    status_for_probe.set_subtitle("测试中…");
                    match probe(&normalized) {
                        Ok(detail) => status_for_probe.set_subtitle(&detail),
                        Err(error) => status_for_probe.set_subtitle(&format!("连接失败：{error}")),
                    }
                }
                None => status_for_probe.set_subtitle("地址无法解析，无法测试"),
            }
        });

        // 清除：入口清空 + 落盘清除键。
        let save_for_clear = context.on_save.clone();
        let url_for_clear = url_entry.clone();
        let status_for_clear = status_row.clone();
        clear_button.connect_clicked(move |_| {
            url_for_clear.set_text("");
            match save_for_clear(None) {
                Ok(()) => status_for_clear.set_subtitle("已清除服务端地址（未配置）"),
                Err(error) => status_for_clear.set_subtitle(&format!("清除失败：{error}")),
            }
        });

        page.append(&address_group);

        // —— 局域网发现候选（B-3 起汇入 mDNS/子网扫描；本批环境变量兜底）——
        let discovery_group = adw::PreferencesGroup::builder()
            .title("局域网发现候选")
            .description(
                "同一局域网内的候选服务端；点击「使用」填入地址（mDNS 与子网扫描随发现批次接入）",
            )
            .build();
        if context.candidates.is_empty() {
            let empty = adw::ActionRow::builder()
                .title("暂无候选")
                .subtitle("可设置 HERMIT_SERVER 环境变量，或手动输入地址")
                .build();
            discovery_group.add(&empty);
        }
        for candidate in &context.candidates {
            let row = adw::ActionRow::builder()
                .title(&candidate.base_url)
                .subtitle(candidate_subtitle(candidate))
                .build();
            let use_button = gtk4::Button::with_label("使用");
            use_button.add_css_class("hermitix-btn-ghost");
            let url_for_use = url_entry.clone();
            let base_url = candidate.base_url.clone();
            use_button.connect_clicked(move |_| url_for_use.set_text(&base_url));
            row.add_suffix(&use_button);
            discovery_group.add(&row);
        }
        page.append(&discovery_group);

        Self {
            page,
            url_entry,
            status_row,
            save_button,
            test_button,
        }
    }

    /// 冒烟/测试钩子：入口框当前文本。
    pub fn url_text(&self) -> String {
        self.url_entry.text().to_string()
    }

    /// 冒烟/测试钩子：状态行副标题（预览/保存/探测结果的唯一可见反馈）。
    pub fn status_text(&self) -> String {
        self.status_row
            .subtitle()
            .map(|subtitle| subtitle.to_string())
            .unwrap_or_default()
    }

    /// 冒烟/测试钩子：以编程方式触发保存按钮（emit_clicked，等价真实点击）。
    pub fn activate_save(&self) {
        self.save_button.emit_clicked();
    }

    /// 冒烟/测试钩子：以编程方式触发测试连接按钮。
    pub fn activate_test(&self) {
        self.test_button.emit_clicked();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_text_reports_normalized_or_reason() {
        assert_eq!(
            preview_text("192.168.1.10"),
            "将保存为 http://192.168.1.10:47850"
        );
        assert_eq!(preview_text("  "), "未配置服务端地址（保存空值=清除）");
        assert!(preview_text(":::").contains("无法解析"));
    }

    #[test]
    fn candidate_subtitle_shows_source_version_and_caps() {
        let mut candidate = DiscoveredServer::new(
            "http://nas:47850",
            hermitix_net::discovery::DiscoverySource::Mdns,
        );
        candidate.version = Some("1.2.0".to_string());
        candidate.caps_hint = vec!["games".to_string(), "sync".to_string()];
        let subtitle = candidate_subtitle(&candidate);
        assert!(subtitle.contains("来源：mDNS"));
        assert!(subtitle.contains("版本 1.2.0"));
        assert!(subtitle.contains("能力 games/sync"));
    }

    #[test]
    fn candidate_subtitle_handles_missing_metadata() {
        let candidate = DiscoveredServer::new(
            "http://scan:47850",
            hermitix_net::discovery::DiscoverySource::SubnetScan,
        );
        assert_eq!(candidate_subtitle(&candidate), "来源：子网扫描版本未知");
    }
}

//! 诊断报告区（㊺轮 · Q-P50d；设置页「关于·诊断」分区）。
//!
//! 规范依据：05 §6.8（报告内容字段 + 导出前过脱敏过滤器 + 文件名含 Profile + 时间戳）。
//!
//! 口径：
//! - 执行器由 **app 注入**（写文件能力在 app 层；UI 只发请求）→ `None` = **未注入** → 按钮**禁用**
//!   （禁造点了没反应的假控件）；
//! - 结果**显式回显**（成功 = 落盘路径；失败 = 原因）→ 禁静默；
//! - **客户端不代开**文件（打开 = 桌面集成，见 Q-P30b 待裁决）。

use std::rc::Rc;

use gtk4::prelude::*;
use gtk4::{Label, Orientation};
use libadwaita as adw;
use libadwaita::prelude::*;

/// 诊断报告**执行器**类型（app 注入）：无参 → 返回落盘路径（成功）或错误原因（失败）。
pub type DiagnosticExportFn = dyn Fn() -> Result<String, String>;

/// 诊断报告区上下文（由 app 注入执行器）。
#[derive(Clone, Default)]
pub struct DiagnosticContext {
    /// 导出执行器（`None` = 未注入 → 按钮禁用）。
    pub on_export: Option<Rc<DiagnosticExportFn>>,
}

/// 诊断报告区（独立 `PreferencesGroup`；adw 分组**不可嵌套** → 与「关于」「意见反馈」并列）。
pub struct DiagnosticSection {
    /// 区容器。
    pub page: gtk4::Box,
}

impl DiagnosticSection {
    /// 构建诊断报告区（按钮初始**禁用**，待注入执行器后启用）。
    pub fn build(context: &DiagnosticContext) -> Self {
        let page = gtk4::Box::new(Orientation::Vertical, 12);
        let group = adw::PreferencesGroup::builder().title("诊断").build();

        let info_row = adw::ActionRow::builder()
            .title("诊断报告")
            .subtitle("版本 / 渠道 / Profile / 服务端地址 / 能力集摘要（导出前自动脱敏）")
            .build();
        let status = Label::new(Some("未导出"));
        status.set_halign(gtk4::Align::Start);
        status.add_css_class("hermitix-caption");
        let status_row = adw::ActionRow::builder().build();
        status_row.add_prefix(&status);

        let button = gtk4::Button::with_label("导出诊断报告");
        button.add_css_class("hermitix-btn-ghost");
        button.set_tooltip_text(Some("把诊断摘要写到 Profile 数据目录（不代开文件）"));
        let action_row = adw::ActionRow::builder().title("操作").build();
        action_row.add_suffix(&button);

        match context.on_export.clone() {
            Some(handler) => {
                let for_click = status.clone();
                button.connect_clicked(move |_| match handler() {
                    Ok(path) => {
                        for_click.set_text(&format!("已导出：{path}（请在文件管理器中查看）"))
                    }
                    Err(error) => for_click.set_text(&format!("导出失败：{error}")),
                });
                button.set_sensitive(true);
            }
            None => {
                // 未注入 → 按钮禁用 + 明确说明（禁假控件、禁静默）。
                button.set_sensitive(false);
                status.set_text("诊断导出未启用（执行器未注入）");
            }
        }

        group.add(&info_row);
        group.add(&status_row);
        group.add(&action_row);
        page.append(&group);
        Self { page }
    }
}

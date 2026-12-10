//! 意见反馈区块（卷F4:80「关于·诊断」区 → 04 §4.1 `POST /api/feedback`，MEDIA-43）。
//!
//! 纪律：
//! - **UI 零网络**（R3）：提交动作走 app 注入的回调 `on_submit`（本模块只呈现与反馈）；
//! - **受理语义**：回调 Ok = **已受理发送请求**（服务端仅 tracing **不落库** → 禁承诺送达）；
//!   本地前置失败（未配置服务端地址 / 未登录）由 app 侧回 Err → 状态行**明确回显**；
//! - **空内容禁提交**（禁发必失败请求；客户端侧先行校验在 media crate 再兜一层）；
//! - 提交中**禁用按钮**（防重复提交）。
//!
//! 形态口径：F4:80 只规定「**意见反馈**」入口（**未规定多行**）→ 用 **adw EntryRow 单行输入**：
//! `gtk4` 0.11 的 `TextView::buffer` **同名歧义**（builder `buffer(self, &impl IsA<TextBuffer>)` 与
//! getter `buffer(&self) -> TextBuffer`）会触发 `'static` 借用报错且临时 owned buffer 悬垂 →
//! 多行输入暂缓（登记 Q-P51 的后续项），本轮用单行输入把入口跑通。
//!
//! GTK 口径（gtk4 0.11 / glib）：`connect_*` 来自 `Signal` trait，要求 `Self: 'static`；
//! 在**字段**上直接调用会把 `Self` 推成 `&T`（借用 `self`）→ 借用逃逸报错。
//! → 一律**在 owned 局部变量上连接信号**（同 `server_settings.rs` 既有范式，天然规避）。

use std::rc::Rc;

use gtk4::prelude::*;
use libadwaita as adw;
use libadwaita::prelude::*;

/// 提交回调（app 注入）：入参=反馈正文；Ok=**已受理发送请求**；Err=本地前置失败原因。
pub type FeedbackFn = Rc<dyn Fn(&str) -> Result<(), String>>;

/// 反馈区块上下文（app 组装层注入）。
#[derive(Clone)]
pub struct FeedbackSettingsContext {
    pub on_submit: FeedbackFn,
}

/// 意见反馈区块（adw 分组：输入行 + 状态行 + 操作行）。
#[derive(Clone)]
pub struct FeedbackSettingsPage {
    /// 区块根（入设置页分区卡）。
    pub page: gtk4::Box,
    pub(crate) entry_row: adw::EntryRow,
    status_row: adw::ActionRow,
    submit_button: gtk4::Button,
}

impl FeedbackSettingsPage {
    /// 构建反馈区块。
    pub fn build(context: &FeedbackSettingsContext) -> Self {
        let page = gtk4::Box::new(gtk4::Orientation::Vertical, 12);
        page.add_css_class("hermitix-feedback-page");

        let group = adw::PreferencesGroup::builder()
            .title("意见反馈")
            .description("反馈将发送到服务端日志（仅记录，不落库）")
            .build();

        let entry_row = adw::EntryRow::builder()
            .title("意见反馈")
            .show_apply_button(true)
            .build();

        let status_row = adw::ActionRow::builder()
            .title("状态")
            .subtitle("尚未提交")
            .build();

        let submit_button = gtk4::Button::with_label("发送反馈");
        submit_button.add_css_class("hermitix-btn");
        // 空内容 → 禁用（禁发必失败请求）。
        submit_button.set_sensitive(false);

        let action_row = adw::ActionRow::builder().title("操作").build();
        action_row.add_suffix(&submit_button);

        group.add(&entry_row);
        group.add(&status_row);
        group.add(&action_row);
        page.append(&group);

        let panel = Self {
            page,
            entry_row,
            status_row,
            submit_button,
        };
        panel.wire(context);
        panel
    }

    /// 接线：正文变更 → 更新提交可用性；提交（按钮 / Entry 回车）→ 调回调并回显状态。
    fn wire(&self, context: &FeedbackSettingsContext) {
        let on_submit = context.on_submit.clone();
        let button_for_changed = self.submit_button.clone();
        self.entry_row.connect_changed(move |entry| {
            let text = entry.text();
            button_for_changed.set_sensitive(!text.trim().is_empty());
        });

        let on_submit_button = on_submit.clone();
        let entry_for_button = self.entry_row.clone();
        let status_for_button = self.status_row.clone();
        let button_for_button = self.submit_button.clone();
        self.submit_button.connect_clicked(move |_| {
            submit_feedback(
                &entry_for_button,
                &status_for_button,
                &button_for_button,
                &on_submit_button,
            );
        });

        let on_submit_apply = on_submit.clone();
        let entry_for_apply = self.entry_row.clone();
        let status_for_apply = self.status_row.clone();
        let button_for_apply = self.submit_button.clone();
        self.entry_row.connect_apply(move |_| {
            submit_feedback(
                &entry_for_apply,
                &status_for_apply,
                &button_for_apply,
                &on_submit_apply,
            );
        });
    }
}

/// 提交收敛函数（按钮与 Entry 回车共用）：取正文 → 调回调 → 回显状态 → 清空输入。
fn submit_feedback(
    entry_row: &adw::EntryRow,
    status_row: &adw::ActionRow,
    submit_button: &gtk4::Button,
    on_submit: &FeedbackFn,
) {
    let text = entry_row.text().trim().to_string();
    if text.is_empty() {
        status_row.set_subtitle("反馈内容不能为空");
        return;
    }
    // 提交中禁用（防重复提交）。
    submit_button.set_sensitive(false);
    match on_submit(&text) {
        Ok(()) => {
            // **受理语义**：不承诺送达（服务端仅 tracing 不落库）。
            status_row.set_subtitle("已提交发送请求（是否送达以服务端日志为准）");
            entry_row.set_text("");
            submit_button.set_sensitive(false);
        }
        Err(reason) => {
            status_row.set_subtitle(&format!("发送失败：{reason}"));
            submit_button.set_sensitive(true);
        }
    }
}

/// 反馈正文裁剪（纯函数，供测试与提交路径共用）：去首尾空白，保留内部换行。
pub fn trim_feedback_text(text: &str) -> String {
    text.trim().to_string()
}

#[cfg(test)]
mod tests {
    /// 纯函数口径：反馈正文**裁剪空白**（提交前 trim；空 → 禁发）。
    #[test]
    fn feedback_text_trim_and_blank_check() {
        assert_eq!(super::trim_feedback_text("  hello  "), "hello");
        assert!(
            super::trim_feedback_text("   \n\t").is_empty(),
            "全空白应视为空"
        );
        assert_eq!(super::trim_feedback_text("line1\nline2"), "line1\nline2");
    }
}

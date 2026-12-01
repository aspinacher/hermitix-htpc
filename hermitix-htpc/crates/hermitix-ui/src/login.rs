//! 登录页（任务 B-2：用户登录页面；B-2b 弹窗页内化：模态窗 → 内容栈页）。
//!
//! 契约口径：
//! - 登录请求（用户名/密码）由 app 组装层经 `LoginBridge` 注入的执行器完成
//!   （lobby `AuthAdapter` → `/api/auth/login`，令牌轮换由 net TokenStore 托管）；
//!   本模块只做表单呈现、客户端校验与结果反馈，零网络直连。
//! - 异步桥（05 §9.3 UiMsg 同款通道）：`async_channel` sender 由 app 持入 tokio
//!   任务，结果经 `glib::spawn_future_local` 回合 GTK 主循环（R6/GLib 单线程纪律）。
//! - 「登出」为本地会话清除（服务端无 logout 端点；设备吊销走
//!   `/api/devices/{id}/revoke`，随账号管理批次接入）；remember/tokens.json 持久化
//!   随 hermitix-settings 批次落地，本页不提供「记住我」复选框（禁假功能）。
//! - 未配置服务端地址时提交：直接失败反馈（禁默认地址兜底，反硬编码纪律）。
//!
//! 形态（B-2b）：本页为 stack 内容页（与总览/五域同构，经 `win.navigate` 切页），
//! 不再是模态窗——头部登录按钮、Ctrl+L 快捷键与侧栏「登录」项共用同一入口；
//! 原「取消」语义（收起弹窗）随模态一并删除。

use std::rc::Rc;

use async_channel::Sender;
use gtk4::prelude::*;

use crate::pages::{page_header, section};

/// 登录请求（表单最小集；密码仅此一次经 channel 交执行器，不落任何持久层）。
#[derive(Debug, Clone)]
pub struct LoginRequest {
    pub username: String,
    pub password: String,
    /// 设备名（服务端 deviceName；缺省由执行器填当前主机名）。
    pub device_name: Option<String>,
}

/// 登录结果：成功携带用户摘要，失败携带人读原因。
#[derive(Debug, Clone)]
pub enum LoginOutcome {
    Success(LoggedInUser),
    Failure(String),
}

/// 已登录用户摘要（header 状态与反馈展示用）。
#[derive(Debug, Clone)]
pub struct LoggedInUser {
    pub username: String,
    pub role: String,
}

/// 登录提交（app 注入）：须在 **非 GTK 线程**完成（tokio 任务），结果经
/// `sender` 回传主循环；线程上下文不满足时允许同步直接回传失败。
pub type LoginSubmitFn = Rc<dyn Fn(LoginRequest, Sender<LoginOutcome>) + 'static>;
/// 登出（app 注入）：清除进程内会话（令牌库清空 + 会话引用释放）。
pub type LogoutFn = Rc<dyn Fn() + 'static>;

/// 登录上下文（app 组装层注入；UI 不持有令牌与网络执行器）。
#[derive(Clone)]
pub struct LoginContext {
    /// 当前 Profile 配置的服务端地址（表单展示；None=未配置）。
    pub server_url: Option<String>,
    pub on_submit: LoginSubmitFn,
    pub on_logout: LogoutFn,
}

/// 客户端校验（纯函数）：用户名/密码去空白后均不得为空。
/// 返回 None=校验通过，Some=人读错误原因。
pub fn validate_credentials(username: &str, password: &str) -> Option<String> {
    if username.trim().is_empty() || password.trim().is_empty() {
        return Some("用户名或密码不能为空".to_string());
    }
    None
}

/// 服务端展示文案（纯函数）：None=未配置（禁默认地址兜底）。
pub fn server_display(server_url: Option<&str>) -> String {
    match server_url {
        Some(url) => format!("服务端：{url}"),
        None => "服务端：未配置（请先在设置页配置地址）".to_string(),
    }
}

/// 成功摘要文案（纯函数）。
pub fn success_summary(user: &LoggedInUser) -> String {
    format!("已登录：{}（{}）", user.username, user.role)
}

/// 登录页（B-2b：内容栈页；壳层令牌）。
///
/// 异步桥结构：submit → context.on_submit(request, sender)；本页经
/// `glib::spawn_future_local` 持有 receiver 循环，结果回主线程更新反馈/摘要，
/// 并经 `on_state` 通知壳层（header 状态标签与按钮文案）。
///
/// Clone 为指针级克隆（GTK 封装类型语义），供壳层持有与冒烟驱动。
#[derive(Clone)]
pub struct LoginPage {
    /// 页根（入 stack；与域页同一 CSS 页结构）。
    pub(crate) page: gtk4::Box,
    username_entry: gtk4::Entry,
    password_entry: gtk4::PasswordEntry,
    feedback: gtk4::Label,
    submit_button: gtk4::Button,
    logout_button: gtk4::Button,
    summary: gtk4::Label,
}

impl LoginPage {
    pub fn build(
        context: &LoginContext,
        on_state: impl Fn(Option<LoggedInUser>) + 'static,
    ) -> Self {
        let (page, _hint) = page_header("登录", "登录后同步五域媒体库的服务端数据", &[]);

        let server = gtk4::Label::new(Some(&server_display(context.server_url.as_deref())));
        server.set_halign(gtk4::Align::Start);
        server.add_css_class("hermitix-caption");

        let username_entry = gtk4::Entry::new();
        username_entry.set_placeholder_text(Some("用户名"));
        username_entry.add_css_class("hermitix-entry");
        let password_entry = gtk4::PasswordEntry::new();
        password_entry.set_show_peek_icon(true);
        password_entry.set_placeholder_text(Some("密码"));
        password_entry.add_css_class("hermitix-entry");

        let summary = gtk4::Label::new(Some("未登录"));
        summary.set_halign(gtk4::Align::Start);
        summary.add_css_class("hermitix-body");
        let feedback = gtk4::Label::new(Some(" "));
        feedback.set_halign(gtk4::Align::Start);
        feedback.set_wrap(true);
        feedback.add_css_class("hermitix-hint");

        let submit_button = gtk4::Button::with_label("登录");
        submit_button.add_css_class("hermitix-btn");
        let logout_button = gtk4::Button::with_label("登出");
        logout_button.add_css_class("hermitix-btn-ghost");
        logout_button.set_sensitive(false);
        let buttons = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
        buttons.set_halign(gtk4::Align::Start);
        buttons.append(&submit_button);
        buttons.append(&logout_button);

        let (card, slot) = section("账号");
        slot.append(&server);
        slot.append(&username_entry);
        slot.append(&password_entry);
        slot.append(&summary);
        slot.append(&feedback);
        slot.append(&buttons);
        page.append(&card);

        // —— 提交：客户端校验 → 忙态 → app 执行器（异步桥）——
        let context_for_submit = context.clone();
        let username_for_submit = username_entry.clone();
        let password_for_submit = password_entry.clone();
        let feedback_for_submit = feedback.clone();
        let button_for_busy = submit_button.clone();
        let (sender, receiver) = async_channel::bounded::<LoginOutcome>(1);
        submit_button.connect_clicked(move |_| {
            let username = username_for_submit.text().to_string();
            let password = password_for_submit.text().to_string();
            if let Some(message) = validate_credentials(&username, &password) {
                feedback_for_submit.set_text(&message);
                return;
            }
            button_for_busy.set_sensitive(false);
            feedback_for_submit.set_text("登录中…");
            let request = LoginRequest {
                username,
                password,
                device_name: None,
            };
            (context_for_submit.on_submit)(request, sender.clone());
        });
        // 结果回主线程：反馈 + 壳层状态通知（成功即更新页内摘要与登出入口）。
        let feedback_for_outcome = feedback.clone();
        let button_for_outcome = submit_button.clone();
        let summary_for_outcome = summary.clone();
        let logout_for_outcome = logout_button.clone();
        let on_state = Rc::new(on_state);
        let on_state_for_outcome = on_state.clone();
        gtk4::glib::spawn_future_local(async move {
            while let Ok(outcome) = receiver.recv().await {
                match &outcome {
                    LoginOutcome::Success(user) => {
                        feedback_for_outcome.set_text(&success_summary(user));
                        summary_for_outcome.set_text(&success_summary(user));
                        logout_for_outcome.set_sensitive(true);
                        on_state_for_outcome(Some(user.clone()));
                    }
                    LoginOutcome::Failure(message) => {
                        feedback_for_outcome.set_text(&format!("登录失败：{message}"));
                        on_state_for_outcome(None);
                    }
                }
                button_for_outcome.set_sensitive(true);
            }
        });

        // —— 登出：本地会话清除 + 壳层复位（禁调用不存在的服务端 logout 端点）——
        let on_logout = context.on_logout.clone();
        let feedback_for_logout = feedback.clone();
        let summary_for_logout = summary.clone();
        let logout_button_for_logout = logout_button.clone();
        let on_state_for_logout = on_state.clone();
        logout_button.connect_clicked(move |_| {
            on_logout();
            feedback_for_logout.set_text("已登出（本地会话已清除）");
            summary_for_logout.set_text("未登录");
            logout_button_for_logout.set_sensitive(false);
            on_state_for_logout(None);
        });

        Self {
            page,
            username_entry,
            password_entry,
            feedback,
            submit_button,
            logout_button,
            summary,
        }
    }

    // —— 冒烟/测试钩子 ——

    pub fn username_text(&self) -> String {
        self.username_entry.text().to_string()
    }

    pub fn feedback_text(&self) -> String {
        self.feedback.text().to_string()
    }

    /// 会话摘要钩子（冒烟断言登录/登出后的页内摘要文案）。
    pub fn summary_text(&self) -> String {
        self.summary.text().to_string()
    }

    pub fn submit_busy(&self) -> bool {
        !self.submit_button.is_sensitive()
    }

    pub fn logout_enabled(&self) -> bool {
        self.logout_button.is_sensitive()
    }

    pub fn set_credentials(&self, username: &str, password: &str) {
        self.username_entry.set_text(username);
        self.password_entry.set_text(password);
    }

    pub fn activate_submit(&self) {
        self.submit_button.emit_clicked();
    }

    pub fn activate_logout(&self) {
        self.logout_button.emit_clicked();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validate_rejects_empty_either_field() {
        assert_eq!(
            validate_credentials("  ", "p"),
            Some("用户名或密码不能为空".to_string())
        );
        assert_eq!(
            validate_credentials("u", ""),
            Some("用户名或密码不能为空".to_string())
        );
        assert_eq!(validate_credentials("u", "p"), None);
    }

    #[test]
    fn server_display_marks_unconfigured_without_fallback() {
        assert_eq!(
            server_display(Some("http://nas:47850")),
            "服务端：http://nas:47850"
        );
        assert!(server_display(None).contains("未配置"));
        assert!(!server_display(None).contains("127.0.0.1"));
    }

    #[test]
    fn success_summary_carries_username_and_role() {
        let user = LoggedInUser {
            username: "dad".to_string(),
            role: "admin".to_string(),
        };
        assert_eq!(success_summary(&user), "已登录：dad（admin）");
    }
}

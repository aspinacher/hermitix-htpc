#[allow(unused_imports)]
use super::types::*;
#[allow(unused_imports)]
use crate::pages::{page_header, section};
#[allow(unused_imports)]
use async_channel::Sender;
#[allow(unused_imports)]
use gtk4::gio::prelude::ListModelExt;
#[allow(unused_imports)]
use gtk4::prelude::*;
#[allow(unused_imports)]
use hermitix_core::profile::FamilyMember;
#[allow(unused_imports)]
use hermitix_net::discovery::{normalize_base_url, DiscoveredServer};
#[allow(unused_imports)]
use std::cell::RefCell;
#[allow(unused_imports)]
use std::rc::Rc;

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
    // —— 服务端发现区（B-3）——
    /// 候选下拉（行 0=占位；行 1..=候选，与 `server_candidates` 同序）。
    dropdown: gtk4::DropDown,
    /// 候选重建（Ready 回合 + 冒烟直灌共用：清空旧行 + 占位行 + 新候选 + 回落选中）。
    rebuild_candidates: Rc<dyn Fn(Vec<DiscoveredServer>) + 'static>,
    /// 当前候选集合（行号-1 映射的单一事实源；冒烟 `inject_discovery` 直写）。
    server_candidates: Rc<RefCell<Vec<DiscoveredServer>>>,
    /// 手动地址输入（下拉无候选/广播不可达时的兜底入口）。
    manual_entry: gtk4::Entry,
    /// 发现区反馈行（发现中/计数/失败/已保存）。
    server_feedback: gtk4::Label,
    /// 账号卡服务端行（选定/手动保存后同步刷新）。
    server: gtk4::Label,
    /// 发现触发（重新发现钮 + build 自动发现 + 冒烟钩子共用同一闭包）。
    discover_trigger: Rc<dyn Fn() + 'static>,
    /// 重新发现钮（冒烟轮询忙态用）。
    discover_button: gtk4::Button,
    /// 手动连接钮（冒烟 `activate_connect` 驱动）。
    connect_button: gtk4::Button,
}

impl LoginPage {
    pub fn build(
        context: &LoginContext,
        on_state: impl Fn(Option<LoggedInUser>) + 'static,
        on_server_changed: Option<Rc<dyn Fn(Option<String>)>>,
    ) -> Self {
        let (page, _hint) = page_header("登录", "登录后同步五域媒体库的服务端数据", &[]);

        // 账号卡服务端行：随上方「服务端」卡选定/手动保存同步刷新。
        let server = gtk4::Label::new(Some(&server_display(context.server_url.as_deref())));
        server.set_halign(gtk4::Align::Start);
        server.add_css_class("hermitix-caption");
        // 当前服务端地址（页内单一事实源：选定成功即写，账号卡行与壳层通知
        // 均从此处读，禁双写漂移）。
        let current_server = Rc::new(RefCell::new(context.server_url.clone()));

        // —— 服务端卡（B-3）：下拉候选 + 手动兜底 + 重新发现 ——
        let server_candidates: Rc<RefCell<Vec<DiscoveredServer>>> =
            Rc::new(RefCell::new(Vec::new()));
        let string_list = gtk4::StringList::new(&[SERVER_PICKER_PLACEHOLDER]);
        let dropdown = gtk4::DropDown::new(Some(string_list.clone()), None::<gtk4::Expression>);
        dropdown.set_hexpand(true);
        dropdown.add_css_class("hermitix-entry");

        let manual_entry = gtk4::Entry::new();
        manual_entry.set_placeholder_text(Some("手动地址（如 nas.lan）"));
        manual_entry.add_css_class("hermitix-entry");

        let server_feedback = gtk4::Label::new(Some(&discovering_feedback()));
        server_feedback.set_halign(gtk4::Align::Start);
        server_feedback.set_wrap(true);
        server_feedback.add_css_class("hermitix-hint");

        let discover_button = gtk4::Button::with_label("重新发现");
        discover_button.add_css_class("hermitix-btn-ghost");
        let connect_button = gtk4::Button::with_label("连接");
        connect_button.add_css_class("hermitix-btn");
        let server_buttons = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
        server_buttons.set_halign(gtk4::Align::Start);
        server_buttons.append(&discover_button);
        server_buttons.append(&connect_button);

        let (server_card, server_slot) = section("服务端");
        server_slot.append(&dropdown);
        server_slot.append(&manual_entry);
        server_slot.append(&server_buttons);
        server_slot.append(&server_feedback);
        page.append(&server_card);

        // 候选重建（下拉行 0=占位 + 候选行；计数走 `ListModelExt::n_items`
        // ——gtk4 0.11 StringList 自身无计数直读口，经 gio ListModel 特型取）。
        let rebuild_candidates: Rc<dyn Fn(Vec<DiscoveredServer>) + 'static> = {
            let string_list = string_list.clone();
            let store = server_candidates.clone();
            Rc::new(move |candidates: Vec<DiscoveredServer>| {
                string_list.splice(0, string_list.n_items(), &[SERVER_PICKER_PLACEHOLDER]);
                for candidate in &candidates {
                    let label = server_option_label(candidate);
                    string_list.append(&label);
                }
                *store.borrow_mut() = candidates;
            })
        };
        let rebuild_candidates_for_trigger = rebuild_candidates.clone();

        // 发现回合：app 执行器（std::thread 承载 mDNS 浏览）→ channel → 主循环。
        let dropdown_for_trigger = dropdown.clone();
        let discover_trigger: Rc<dyn Fn() + 'static> = {
            let context = context.clone();
            let rebuild_candidates = rebuild_candidates_for_trigger.clone();
            let server_feedback = server_feedback.clone();
            let discover_button = discover_button.clone();
            Rc::new(move || {
                server_feedback.set_text(&discovering_feedback());
                discover_button.set_sensitive(false);
                let Some(on_discover) = context.on_discover.clone() else {
                    server_feedback.set_text(&discovery_disabled_feedback());
                    discover_button.set_sensitive(true);
                    return;
                };
                let (sender, receiver) = async_channel::bounded::<DiscoveryEvent>(1);
                on_discover(sender);
                let rebuild_candidates = rebuild_candidates.clone();
                let server_feedback = server_feedback.clone();
                let discover_button = discover_button.clone();
                let dropdown = dropdown_for_trigger.clone();
                gtk4::glib::spawn_future_local(async move {
                    // 单回合：收到 Ready/Failed 即收敛（发送方随执行器线程结束
                    // 而 drop，recv 报错时静默退出循环）。
                    while let Ok(event) = receiver.recv().await {
                        match event {
                            DiscoveryEvent::Ready(candidates) => {
                                let count = candidates.len();
                                (rebuild_candidates)(candidates);
                                dropdown.set_selected(0);
                                server_feedback.set_text(&discovery_feedback(count));
                            }
                            DiscoveryEvent::Failed(reason) => {
                                server_feedback.set_text(&discovery_failed_feedback(&reason));
                            }
                        }
                    }
                    discover_button.set_sensitive(true);
                });
            })
        };
        let discover_on_click = discover_trigger.clone();
        discover_button.connect_clicked(move |_| discover_on_click());

        // 下拉选定 → on_select 归一化落盘（用户指令「下拉选择即可」：选中即保存）。
        let select_from_candidate: Rc<dyn Fn(u32)> = Rc::new({
            let context = context.clone();
            let server_candidates = server_candidates.clone();
            let server_feedback = server_feedback.clone();
            let server = server.clone();
            let current_server = current_server.clone();
            let on_server_changed = on_server_changed.clone();
            move |row: u32| {
                if row == 0 {
                    return; // 占位行：不动作（重建会回落至此，勿清反馈）
                }
                let candidates = server_candidates.borrow();
                let Some(candidate) = candidate_at(&candidates, row as usize) else {
                    server_feedback.set_text("所选候选项已失效，请重新发现");
                    return;
                };
                let base_url = candidate.base_url.clone();
                let Some(on_select) = context.on_select.clone() else {
                    server_feedback.set_text(&select_disabled_feedback());
                    return;
                };
                drop(candidates);
                match on_select(base_url.clone()) {
                    Ok(()) => {
                        *current_server.borrow_mut() = Some(base_url.clone());
                        server.set_text(&server_display(Some(&base_url)));
                        server_feedback.set_text(&select_feedback(&base_url));
                        if let Some(notify) = &on_server_changed {
                            notify(Some(base_url));
                        }
                    }
                    Err(error) => server_feedback.set_text(&format!("保存失败：{error}")),
                }
            }
        });
        let select_for_change = select_from_candidate.clone();
        dropdown.connect_selected_item_notify(move |dropdown| {
            select_for_change(dropdown.selected());
        });

        // 手动连接：normalize 预览 → on_select（raw 交 app 归一化落盘，同设置页键）。
        let manual_connect = {
            let context = context.clone();
            let manual_entry = manual_entry.clone();
            let server_feedback = server_feedback.clone();
            let server = server.clone();
            let current_server = current_server.clone();
            let on_server_changed = on_server_changed.clone();
            let dropdown = dropdown.clone();
            move || {
                let raw = manual_entry.text().to_string();
                let Some(base_url) = normalize_base_url(&raw) else {
                    server_feedback.set_text(&manual_preview(&raw));
                    return;
                };
                let Some(on_select) = context.on_select.clone() else {
                    server_feedback.set_text(&select_disabled_feedback());
                    return;
                };
                match on_select(raw) {
                    Ok(()) => {
                        *current_server.borrow_mut() = Some(base_url.clone());
                        server.set_text(&server_display(Some(&base_url)));
                        server_feedback.set_text(&select_feedback(&base_url));
                        dropdown.set_selected(0); // 回落占位行（notify 行 0 无动作）
                        if let Some(notify) = &on_server_changed {
                            notify(Some(base_url));
                        }
                    }
                    Err(error) => server_feedback.set_text(&format!("保存失败：{error}")),
                }
            }
        };
        connect_button.connect_clicked(move |_| manual_connect());

        // —— 成员卡（Q1）：家庭清单 + 切换入口（app 注入 relaunch，先退后起）——
        let (members_card, members_slot) = section("成员");
        let members_feedback = gtk4::Label::new(Some(" "));
        members_feedback.set_halign(gtk4::Align::Start);
        members_feedback.set_wrap(true);
        members_feedback.add_css_class("hermitix-hint");
        for member in &context.members {
            let label = member_label(member, &context.current_profile);
            let row = gtk4::Button::with_label(&label);
            row.add_css_class("hermitix-btn-ghost");
            row.set_hexpand(true);
            row.set_halign(gtk4::Align::Fill);
            // 点击闭包预克隆（禁嵌套闭包直捕外层 captured 变量——E0507 范式）：
            // 当前成员=无动作反馈；其余=app 切换执行器（None=显式未启用）。
            let name = member.name.clone();
            let current = context.current_profile.clone();
            let on_switch = context.on_switch.clone();
            let members_feedback = members_feedback.clone();
            row.connect_clicked(move |_| {
                if name == current {
                    members_feedback.set_text(&current_member_feedback(&current));
                    return;
                }
                let Some(on_switch) = on_switch.clone() else {
                    members_feedback.set_text(&switch_disabled_feedback());
                    return;
                };
                match on_switch(name.clone()) {
                    Ok(()) => members_feedback.set_text(&switch_started_feedback(&name)),
                    Err(error) => members_feedback.set_text(&format!("切换失败：{error}")),
                }
            });
            members_slot.append(&row);
        }
        members_slot.append(&members_feedback);
        page.append(&members_card);

        // —— 账号卡 ——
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

        // —— 注册卡（Q2-b：引导态创建管理员；非引导=服务端 401/403 显式失败）——
        // 位置在账号卡之后构建、先于账号卡 append（视觉序：成员 → 注册 → 账号），
        // 因成功回执要复用账号卡的 summary/登出入口 widgets。
        let (register_card, register_slot) = section("注册");
        let register_username = gtk4::Entry::new();
        register_username.set_placeholder_text(Some("新用户名（2-64 位小写字母/数字/_-）"));
        register_username.add_css_class("hermitix-entry");
        let register_password = gtk4::PasswordEntry::new();
        register_password.set_show_peek_icon(true);
        register_password.set_placeholder_text(Some("密码（6-128 位）"));
        register_password.add_css_class("hermitix-entry");
        let register_email = gtk4::Entry::new();
        register_email.set_placeholder_text(Some("邮箱（可选）"));
        register_email.add_css_class("hermitix-entry");
        let register_feedback = gtk4::Label::new(Some(&register_hint()));
        register_feedback.set_halign(gtk4::Align::Start);
        register_feedback.set_wrap(true);
        register_feedback.add_css_class("hermitix-hint");
        let register_button = gtk4::Button::with_label("创建账号");
        register_button.add_css_class("hermitix-btn");
        register_slot.append(&register_username);
        register_slot.append(&register_password);
        register_slot.append(&register_email);
        register_slot.append(&register_feedback);
        register_slot.append(&register_button);

        // 注册提交（E0507 范式：预克隆后 move；None=显式未启用反馈）。
        let context_for_register = context.clone();
        let register_username_for_click = register_username.clone();
        let register_password_for_click = register_password.clone();
        let register_email_for_click = register_email.clone();
        let register_feedback_for_click = register_feedback.clone();
        let register_button_for_click = register_button.clone();
        let (register_sender, register_receiver) = async_channel::bounded::<LoginOutcome>(1);
        register_button.connect_clicked(move |_| {
            let username = register_username_for_click.text().to_string();
            let password = register_password_for_click.text().to_string();
            if let Some(message) = validate_registration(&username, &password) {
                register_feedback_for_click.set_text(&message);
                return;
            }
            register_button_for_click.set_sensitive(false);
            register_feedback_for_click.set_text("注册中…");
            let email = {
                let raw = register_email_for_click.text().to_string();
                if raw.trim().is_empty() {
                    None
                } else {
                    Some(raw)
                }
            };
            let request = RegisterRequest {
                username,
                password,
                email,
            };
            let Some(on_register) = context_for_register.on_register.clone() else {
                register_button_for_click.set_sensitive(true);
                register_feedback_for_click.set_text(&register_disabled_feedback());
                return;
            };
            (on_register)(request, register_sender.clone());
        });

        page.append(&register_card);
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

        // 注册结果回主线程：与登录同口径（成功入会话=更新摘要/登出入口/壳层状态）；
        // 置于 on_state 包装之后，复用同一 Rc 句柄（禁提前 move）。
        let register_feedback_for_outcome = register_feedback.clone();
        let register_button_for_outcome = register_button.clone();
        let summary_for_register = summary.clone();
        let logout_for_register = logout_button.clone();
        let on_state_for_register = on_state.clone();
        gtk4::glib::spawn_future_local(async move {
            while let Ok(outcome) = register_receiver.recv().await {
                match &outcome {
                    LoginOutcome::Success(user) => {
                        register_feedback_for_outcome.set_text(&success_summary(user));
                        summary_for_register.set_text(&success_summary(user));
                        logout_for_register.set_sensitive(true);
                        register_button_for_outcome.set_sensitive(true);
                        on_state_for_register(Some(user.clone()));
                    }
                    LoginOutcome::Failure(message) => {
                        register_feedback_for_outcome.set_text(&format!("注册失败：{message}"));
                        register_button_for_outcome.set_sensitive(true);
                        on_state_for_register(None);
                    }
                }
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

        // build 自动发现一轮（用户指令「登录页 mDNS 自动发现」：进页即有候选）。
        discover_trigger();

        Self {
            page,
            username_entry,
            password_entry,
            feedback,
            submit_button,
            logout_button,
            summary,
            dropdown,
            rebuild_candidates,
            server_candidates,
            manual_entry,
            server_feedback,
            server,
            discover_trigger,
            discover_button,
            connect_button,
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

    // —— 服务端发现区钩子（B-3 冒烟驱动）——

    /// 候选项标签列表（行 1..=n，与页内下拉同序；不含占位行）。
    pub fn server_options(&self) -> Vec<String> {
        self.server_candidates
            .borrow()
            .iter()
            .map(server_option_label)
            .collect()
    }

    /// 当前选中候选的 base_url（占位行/越界=None）。
    pub fn selected_server(&self) -> Option<String> {
        let row = self.dropdown.selected() as usize;
        if row == 0 {
            return None;
        }
        self.server_candidates
            .borrow()
            .get(row - 1)
            .map(|server| server.base_url.clone())
    }

    /// 选中指定候选（行号 0..n-1 → 下拉行 +1；选中即触发选定保存）。
    pub fn activate_select_server(&self, index: usize) {
        self.dropdown.set_selected(index as u32 + 1);
    }

    /// 触发一轮重新发现（与页内「重新发现」钮同一闭包）。
    pub fn activate_discover(&self) {
        (self.discover_trigger)();
    }

    /// 手动连接（与页内「连接」钮同一闭包；文本经 `set_manual_server` 预设）。
    pub fn activate_connect(&self) {
        self.connect_button.emit_clicked();
    }

    /// 预设手动地址输入框文本。
    pub fn set_manual_server(&self, raw: &str) {
        self.manual_entry.set_text(raw);
    }

    /// 直灌候选（冒烟专用：绕过 mDNS 发现执行器，等效 Ready 回合）。
    /// 与发现回合同一重建路径（`rebuild_candidates`）+ 反馈行同步。
    pub fn inject_discovery(&self, servers: Vec<DiscoveredServer>) {
        let count = servers.len();
        (self.rebuild_candidates)(servers);
        self.dropdown.set_selected(0);
        self.server_feedback.set_text(&discovery_feedback(count));
    }

    /// 发现区反馈文案（冒烟断言发现/保存回合）。
    pub fn server_feedback_text(&self) -> String {
        self.server_feedback.text().to_string()
    }

    /// 账号卡服务端行文案（冒烟断言选定后页内同步刷新）。
    pub fn server_display_text(&self) -> String {
        self.server.text().to_string()
    }

    /// 发现中忙态（冒烟轮询「重新发现」忙/闲，禁固定 sleep）。
    pub fn discover_busy(&self) -> bool {
        !self.discover_button.is_sensitive()
    }
}

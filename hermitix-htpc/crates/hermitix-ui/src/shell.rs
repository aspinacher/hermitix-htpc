//! UiShell：窗口层级宿主（05-前端实现详设 §9.1，布局改版）。
//!
//! 层级契约：`ApplicationWindow → UiShell(HeaderBar/NavRail/Content/StatusBar)
//! → DomainHost → 域页面树`；浮层（Toast/PIN/锁定遮罩）归壳级 Overlay，本骨架
//! 预留 overlay 挂点。DomainHost 不随域销毁——销毁的只是其中挂载的域页面树，
//! 这是「切域不白屏」的结构保证（05 §1 域宿主行）。
//!
//! 布局改版要点（用户反馈驱动）：
//! - HeaderBar 只设一次（窗口 titlebar），内部分三段：左=目录收起，中=全局搜索，
//!   右=连接状态/设置；避免旧版「只有标题文字」的信息浪费。
//! - NavRail 可收起；导航与总览快捷入口共用窗口级 `win.navigate` action，
//!   单一收口保证 active 态与页面切换一致。
//! - Content 用 ScrolledWindow 承载 Stack：小窗口/窄宽下内容可滚，不被压扁。

use std::cell::RefCell;
use std::rc::Rc;

use gtk4::prelude::*;
use gtk4::{
    gio::SimpleAction, Align, ApplicationWindow, Button, Entry, Label, Orientation, Paned,
    PolicyType, ScrolledWindow, Stack, StackTransitionType,
};

use crate::log_panel::{LogLevel, LogPanel};
use crate::preferences::PreferencesWindow;
use crate::server_settings::{ProbeServerFn, SaveServerFn, ServerSettingsContext};
use crate::theme::{Appearance, ThemeController};

/// 域宿主（§1：域 HeaderBar 槽 + NavStack 槽 + 域状态浮层槽；壳持有不销毁）。
///
/// 占位阶段仅挂 content_slot；域 HeaderBar 槽与浮层槽随域接线批次启用，
/// 结构先行以保住「切域不白屏」的层级契约。
pub struct DomainHost {
    root: gtk4::Box,
    /// NavStack 槽：域页面树挂载点（工厂产物插此槽；占位阶段即页面根）。
    pub content_slot: gtk4::Box,
}

impl DomainHost {
    pub fn new() -> Self {
        let root = gtk4::Box::new(Orientation::Vertical, 0);
        let content_slot = gtk4::Box::new(Orientation::Vertical, 0);
        root.append(&content_slot);
        Self { root, content_slot }
    }

    pub fn root(&self) -> &gtk4::Box {
        &self.root
    }
}

impl Default for DomainHost {
    fn default() -> Self {
        Self::new()
    }
}

/// 单一导航收口：切页 + active 态联动（导航按钮与快捷入口共用）。
fn select_view(stack: &Stack, buttons: &[(String, Button)], id: &str) {
    stack.set_visible_child_name(id);
    for (other_id, other_btn) in buttons {
        if other_id == id {
            other_btn.add_css_class("active");
        } else {
            other_btn.remove_css_class("active");
        }
    }
}

/// 壳层：HeaderBar + NavRail(可收起) + Content(滚动 Stack) + StatusBar(折叠日志)。
pub struct UiShell {
    pub window: ApplicationWindow,
    pub stack: Stack,
    pub(crate) theme: ThemeController,
    pub(crate) preferences: Rc<RefCell<Option<PreferencesWindow>>>,
    pub(crate) status_label: Label,
    /// 状态栏日志面板（任务 A：折叠/展开 + Paned 拖拽调高；冒烟断言经此暴露）。
    pub log: Rc<LogPanel>,
    nav_buttons: Vec<(&'static str, Button)>,
}

impl UiShell {
    /// 构建壳层并装配全部占位域页面；外观保存由 app 注入，UI 不持有配置文件。
    pub fn build(
        app: &gtk4::Application,
        theme: ThemeController,
        startup_status: Option<String>,
        on_save: Rc<dyn Fn(Appearance) -> Result<(), String>>,
        server: ServerSettingsContext,
    ) -> UiShell {
        let window = ApplicationWindow::builder()
            .application(app)
            .title("Hermitix")
            .default_width(1280)
            .default_height(800)
            .build();
        // 最小可用尺寸：低于此宽高时内容滚动，不压缩导航与页头。
        window.set_size_request(900, 600);

        let status_label = Label::new(Some(startup_status.as_deref().unwrap_or("就绪")));

        // —— 日志面板（任务 A）：默认折叠，壳层装配时注入宿主 Paned ——
        let log = Rc::new(LogPanel::new());

        // —— NavRail（总览 + 媒体库五域；可通过 HeaderBar 目录键收起）——
        let rail = gtk4::Box::new(Orientation::Vertical, 0);
        rail.add_css_class("hermitix-sidebar");
        rail.set_width_request(crate::theme::SIDEBAR_WIDTH);
        rail.set_valign(Align::Fill);

        let mut nav_buttons = Vec::new();
        for (group, items) in crate::pages::nav_groups() {
            let group_label = Label::new(Some(group));
            group_label.set_halign(Align::Start);
            group_label.add_css_class("hermitix-nav-label");
            rail.append(&group_label);
            for (id, label) in items {
                let btn = Button::builder()
                    .label(label)
                    .action_name("win.navigate")
                    .action_target(&id.to_variant())
                    .build();
                btn.set_halign(Align::Fill);
                btn.add_css_class("hermitix-nav-item");
                rail.append(&btn);
                nav_buttons.push((id, btn));
            }
        }

        // —— Content：Stack 承载各域 DomainHost（切域不白屏：不销毁子页）——
        let stack = Stack::new();
        stack.set_transition_type(StackTransitionType::Crossfade);
        stack.set_vexpand(true);
        stack.set_hexpand(true);

        let shell = UiShell {
            window,
            stack,
            theme,
            preferences: Rc::new(RefCell::new(None)),
            status_label,
            log,
            nav_buttons,
        };

        for (id, label, page) in crate::pages::domain_pages() {
            let host = DomainHost::new();
            host.content_slot.append(&page);
            shell.stack.add_titled(host.root(), Some(id), label);
        }

        // —— 窗口级导航 action：导航按钮与总览快捷入口共用同一收口 ——
        let navigate = SimpleAction::new("navigate", Some(gtk4::glib::VariantTy::STRING));
        let stack_for_action = shell.stack.clone();
        let buttons_for_action: Vec<(String, Button)> = shell
            .nav_buttons
            .iter()
            .map(|(id, btn)| (id.to_string(), btn.clone()))
            .collect();
        // 导航日志与状态回写：id→页面显示名按注册表对账（pages::PAGES 单一事实源）。
        let page_labels: Vec<(String, String)> = crate::pages::PAGES
            .iter()
            .map(|(id, label)| (id.to_string(), label.to_string()))
            .collect();
        let log_for_nav = shell.log.clone();
        let status_for_nav = shell.status_label.clone();
        navigate.connect_activate(move |_, param| {
            let id = param.and_then(|p| p.str()).unwrap_or_default();
            select_view(&stack_for_action, &buttons_for_action, id);
            if let Some((_, label)) = page_labels.iter().find(|(page_id, _)| page_id == id) {
                log_for_nav.append(LogLevel::Info, &format!("导航：{label}（{id}）"));
                status_for_nav.set_text(&format!("当前：{label}"));
            }
        });
        shell.window.add_action(&navigate);

        // —— HeaderBar（窗口 layer，三段式工具条）——
        let header = gtk4::HeaderBar::new();
        header.add_css_class("hermitix-header");
        let toggle = Button::with_label("目录");
        toggle.add_css_class("hermitix-btn-ghost");
        let rail_for_toggle = rail.clone();
        let rail_log = shell.log.clone();
        toggle.connect_clicked(move |_| {
            let shown = !rail_for_toggle.is_visible();
            rail_for_toggle.set_visible(shown);
            rail_log.append(
                LogLevel::Info,
                if shown {
                    "侧栏展开"
                } else {
                    "侧栏收起"
                },
            );
        });
        header.pack_start(&toggle);

        let search = Entry::new();
        search.set_placeholder_text(Some("搜索图片 / 音乐 / 书籍 …"));
        search.set_width_request(220);
        search.add_css_class("hermitix-entry");
        header.set_title_widget(Some(&search));
        let search_status = shell.status_label.clone();
        let search_log = shell.log.clone();
        search.connect_changed(move |entry| {
            let term = entry.text().to_string();
            let text = if term.is_empty() {
                "就绪".to_string()
            } else {
                format!("搜索：{term}（检索接线随域批次）")
            };
            search_status.set_text(&text);
        });
        // 检索落日志走 Enter 提交（connect_activate）：逐字符 changed 太噪。
        search.connect_activate(move |entry| {
            let term = entry.text().to_string();
            if !term.is_empty() {
                search_log.append(LogLevel::Info, &format!("检索：{term}"));
            }
        });

        let connection = Label::new(Some("服务已连接"));
        connection.add_css_class("hermitix-status");
        header.pack_end(&connection);
        let settings = Button::builder()
            .label("设置")
            .action_name("win.preferences")
            .build();
        settings.add_css_class("hermitix-btn-ghost");
        header.pack_end(&settings);

        // 外观设置与导航同属窗口动作：按钮、快捷键、冒烟测试共用唯一入口。
        let preferences_action = SimpleAction::new("preferences", None);
        let window_for_preferences = shell.window.clone();
        let theme_for_preferences = shell.theme.clone();
        let preferences_slot = shell.preferences.clone();
        let preferences_status = shell.status_label.clone();
        let preferences_log = shell.log.clone();
        preferences_action.connect_activate(move |_, _| {
            preferences_log.append(LogLevel::Info, "打开外观设置");
            if preferences_slot.borrow().is_none() {
                let status = preferences_status.clone();
                let save = on_save.clone();
                let save_log = preferences_log.clone();
                // 服务端设置反馈包装（任务 B-1）：持久化回调由 app 注入，此处只补
                // 状态栏与日志回写，与外观保存同一反馈口径。
                let server_save: SaveServerFn = {
                    let inner_save = server.on_save.clone();
                    let save_status = preferences_status.clone();
                    let save_log = preferences_log.clone();
                    Rc::new(move |server_url: Option<String>| {
                        let target = server_url.clone().unwrap_or_else(|| "（清除）".to_string());
                        match inner_save(server_url) {
                            Ok(()) => {
                                save_status.set_text(&format!("服务端地址已保存：{target}"));
                                save_log
                                    .append(LogLevel::Info, &format!("服务端地址已保存：{target}"));
                                Ok(())
                            }
                            Err(error) => {
                                save_status.set_text(&format!("服务端地址保存失败：{error}"));
                                save_log.append(
                                    LogLevel::Warn,
                                    &format!("服务端地址保存失败：{error}"),
                                );
                                Err(error)
                            }
                        }
                    })
                };
                let server_probe: ProbeServerFn = {
                    let inner_probe = server.on_probe.clone();
                    let probe_status = preferences_status.clone();
                    let probe_log = preferences_log.clone();
                    Rc::new(move |base_url: &str| match inner_probe(base_url) {
                        Ok(detail) => {
                            probe_status.set_text(&format!("服务端测试：{detail}"));
                            probe_log.append(LogLevel::Info, &format!("服务端测试：{detail}"));
                            Ok(detail)
                        }
                        Err(error) => {
                            probe_status.set_text(&format!("服务端测试失败：{error}"));
                            probe_log.append(LogLevel::Warn, &format!("服务端测试失败：{error}"));
                            Err(error)
                        }
                    })
                };
                let server_context = ServerSettingsContext {
                    server_url: server.server_url.clone(),
                    candidates: server.candidates.clone(),
                    on_save: server_save,
                    on_probe: server_probe,
                };
                let preferences = PreferencesWindow::build(
                    &window_for_preferences,
                    &theme_for_preferences,
                    move |appearance| {
                        let summary = format!(
                            "{} · 字号 {}",
                            appearance.theme.label(),
                            appearance.font_scale.label()
                        );
                        match save(appearance) {
                            Ok(()) => {
                                save_log.append(LogLevel::Info, &format!("外观已保存：{summary}"));
                                status.set_text(&format!("外观已保存：{summary}"));
                            }
                            Err(error) => {
                                save_log.append(LogLevel::Warn, &format!("外观保存失败：{error}"));
                                status.set_text(&format!(
                                    "外观仅本次生效（{summary}），保存失败：{error}"
                                ));
                            }
                        }
                    },
                    &server_context,
                );
                *preferences_slot.borrow_mut() = Some(preferences);
            }
            if let Some(preferences) = preferences_slot.borrow().as_ref() {
                preferences.present();
            }
        });
        shell.window.add_action(&preferences_action);

        // —— 日志面板折叠/展开 action：状态栏按钮与 F12 共用唯一收口 ——
        let log_for_action = shell.log.clone();
        let log_action = SimpleAction::new("toggle-log", None);
        log_action.connect_activate(move |_, _| {
            let next = !log_for_action.is_expanded();
            log_for_action.set_expanded(next);
        });
        shell.window.add_action(&log_action);
        shell.window.set_titlebar(Some(&header));

        // —— body：可收起 NavRail + 可滚动 Content ——
        let body = gtk4::Box::new(Orientation::Horizontal, 0);
        body.append(&rail);
        let scroll = ScrolledWindow::new();
        scroll.set_hscrollbar_policy(PolicyType::Never);
        scroll.set_child(Some(&shell.stack));
        scroll.set_vexpand(true);
        scroll.set_hexpand(true);
        body.append(&scroll);

        // —— 日志面板（任务 A）：Paned 承载 body + Revealer(log)，分隔条即拖拽调高手柄 ——
        let log_paned = Paned::new(Orientation::Vertical);
        log_paned.add_css_class("hermitix-log-paned");
        log_paned.set_start_child(Some(&body));
        log_paned.set_end_child(Some(shell.log.widget()));
        log_paned.set_vexpand(true);
        log_paned.set_hexpand(true);
        // resize-start-child 默认 TRUE：窗口缩放由 body 吸收，日志面板保持拖拽高度。
        shell.log.attach_paned(&log_paned);

        // —— 根纵向容器：Paned(body+log) / statusbar（标题栏在窗口层，不占内容行）——
        let root = gtk4::Box::new(Orientation::Vertical, 0);
        root.add_css_class("hermitix-root");
        root.append(&log_paned);

        // —— StatusBar（footer32）：左=状态文案，右=日志折叠按钮 + 域计数 ——
        let statusbar = gtk4::Box::new(Orientation::Horizontal, 0);
        statusbar.add_css_class("hermitix-statusbar");
        statusbar.set_height_request(crate::theme::STATUSBAR_HEIGHT);
        shell.status_label.set_halign(Align::Start);
        shell.status_label.set_margin_start(16);
        shell.status_label.add_css_class("hermitix-status");
        statusbar.append(&shell.status_label);
        let log_toggle = shell.log.toggle_button();
        log_toggle.set_hexpand(true);
        log_toggle.set_halign(Align::End);
        statusbar.append(&log_toggle);
        let domain_count = Label::new(Some("5 域 · 本地缓存就绪"));
        domain_count.set_halign(Align::End);
        domain_count.set_margin_end(16);
        domain_count.add_css_class("hermitix-status");
        statusbar.append(&domain_count);
        root.append(&statusbar);

        shell.window.set_child(Some(&root));
        shell
            .log
            .append(LogLevel::Info, "界面就绪：状态栏与日志面板已启用");
        shell.show_home();
        shell
    }

    /// 状态栏文案（跨页反馈统一出口；Toast 浮层随 COM-05 批次接入）。
    pub fn set_status(&self, text: &str) {
        self.status_label.set_text(text);
    }

    /// 默认落位「总览」。
    pub fn show_home(&self) {
        let buttons: Vec<(String, Button)> = self
            .nav_buttons
            .iter()
            .map(|(id, btn)| (id.to_string(), btn.clone()))
            .collect();
        select_view(&self.stack, &buttons, crate::pages::HOME_ID);
    }
}

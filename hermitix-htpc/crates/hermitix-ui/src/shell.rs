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
    gio::SimpleAction, Align, ApplicationWindow, Button, Entry, Label, Orientation, PolicyType,
    ScrolledWindow, Stack, StackTransitionType,
};

use crate::preferences::PreferencesWindow;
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

/// 壳层：HeaderBar + NavRail(可收起) + Content(滚动 Stack) + StatusBar。
pub struct UiShell {
    pub window: ApplicationWindow,
    pub stack: Stack,
    pub(crate) theme: ThemeController,
    pub(crate) preferences: Rc<RefCell<Option<PreferencesWindow>>>,
    pub(crate) status_label: Label,
    nav_buttons: Vec<(&'static str, Button)>,
}

impl UiShell {
    /// 构建壳层并装配全部占位域页面；外观保存由 app 注入，UI 不持有配置文件。
    pub fn build(
        app: &gtk4::Application,
        theme: ThemeController,
        startup_status: Option<String>,
        on_save: Rc<dyn Fn(Appearance) -> Result<(), String>>,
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
        navigate.connect_activate(move |_, param| {
            let id = param.and_then(|p| p.str()).unwrap_or_default();
            select_view(&stack_for_action, &buttons_for_action, id);
        });
        shell.window.add_action(&navigate);

        // —— HeaderBar（窗口 layer，三段式工具条）——
        let header = gtk4::HeaderBar::new();
        header.add_css_class("hermitix-header");
        let toggle = Button::with_label("目录");
        toggle.add_css_class("hermitix-btn-ghost");
        let rail_for_toggle = rail.clone();
        toggle.connect_clicked(move |_| {
            rail_for_toggle.set_visible(!rail_for_toggle.is_visible());
        });
        header.pack_start(&toggle);

        let search = Entry::new();
        search.set_placeholder_text(Some("搜索图片 / 音乐 / 书籍 …"));
        search.set_width_request(220);
        search.add_css_class("hermitix-entry");
        header.set_title_widget(Some(&search));
        let search_status = shell.status_label.clone();
        search.connect_changed(move |entry| {
            let term = entry.text().to_string();
            let text = if term.is_empty() {
                "就绪".to_string()
            } else {
                format!("搜索：{term}（检索接线随域批次）")
            };
            search_status.set_text(&text);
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
        preferences_action.connect_activate(move |_, _| {
            if preferences_slot.borrow().is_none() {
                let status = preferences_status.clone();
                let save = on_save.clone();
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
                            Ok(()) => status.set_text(&format!("外观已保存：{summary}")),
                            Err(error) => status.set_text(&format!(
                                "外观仅本次生效（{summary}），保存失败：{error}"
                            )),
                        }
                    },
                );
                *preferences_slot.borrow_mut() = Some(preferences);
            }
            if let Some(preferences) = preferences_slot.borrow().as_ref() {
                preferences.present();
            }
        });
        shell.window.add_action(&preferences_action);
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

        // —— 根纵向容器：body / statusbar（标题栏在窗口层，不占内容行）——
        let root = gtk4::Box::new(Orientation::Vertical, 0);
        root.add_css_class("hermitix-root");
        root.append(&body);

        // —— StatusBar（footer32）——
        let statusbar = gtk4::Box::new(Orientation::Horizontal, 0);
        statusbar.add_css_class("hermitix-statusbar");
        statusbar.set_height_request(crate::theme::STATUSBAR_HEIGHT);
        shell.status_label.set_halign(Align::Start);
        shell.status_label.set_margin_start(16);
        shell.status_label.add_css_class("hermitix-status");
        statusbar.append(&shell.status_label);
        let domain_count = Label::new(Some("5 域 · 本地缓存就绪"));
        domain_count.set_halign(Align::End);
        domain_count.set_hexpand(true);
        domain_count.set_margin_end(16);
        domain_count.add_css_class("hermitix-status");
        statusbar.append(&domain_count);
        root.append(&statusbar);

        shell.window.set_child(Some(&root));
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

//! UiShell：窗口层级宿主（05-前端实现详设 §9.1）。
//!
//! 层级契约：`ApplicationWindow → UiShell(HeaderBar/NavRail/Content/StatusBar)
//! → DomainHost → 域页面树`；浮层（Toast/PIN/锁定遮罩）归壳级 Overlay，本骨架
//! 预留 overlay 挂点。DomainHost 不随域销毁——销毁的只是其中挂载的域页面树，
//! 这是「切域不白屏」的结构保证（05 §1 域宿主行）。

use gtk4::prelude::*;
use gtk4::{Align, ApplicationWindow, Button, Label, Orientation, Stack, StackTransitionType};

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

/// 壳层：HeaderBar + NavRail(五域导航) + Content(Stack) + StatusBar。
pub struct UiShell {
    pub window: ApplicationWindow,
    pub stack: Stack,
    status_label: Label,
    /// 导航项（id → 按钮），用于 active 态联动。
    nav_buttons: Vec<(&'static str, Button)>,
}

impl UiShell {
    /// 构建壳层并装配全部占位域页面（pages 工厂注入）。
    pub fn build(app: &gtk4::Application) -> UiShell {
        let window = ApplicationWindow::builder()
            .application(app)
            .title("Hermitix")
            .default_width(1280)
            .default_height(800)
            .build();

        // —— HeaderBar（header64）——
        // 必须设为窗口 titlebar：GTK4 在 Windows 上默认绘制 CSD 标题栏，
        // 若把 HeaderBar 作为内容塞进根 Box 会与之叠加成「双标题栏」。
        let header = gtk4::HeaderBar::new();
        header.add_css_class("hermitix-header");
        let title = Label::new(Some("Hermitix"));
        title.add_css_class("hermitix-title");
        header.set_title_widget(Some(&title));
        window.set_titlebar(Some(&header));

        // —— 根纵向容器：body(横) / statusbar（标题栏在窗口层，不占内容行）——
        let root = gtk4::Box::new(Orientation::Vertical, 0);
        root.add_css_class("hermitix-root");

        let body = gtk4::Box::new(Orientation::Horizontal, 0);

        // —— NavRail（sidebar240，折叠64 随收起批次）——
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
                let btn = Button::new();
                btn.set_label(label);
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

        let mut shell = UiShell {
            window,
            stack,
            status_label: Label::new(Some("就绪")),
            nav_buttons,
        };

        for (id, label, page) in crate::pages::domain_pages() {
            let host = DomainHost::new();
            host.content_slot.append(&page);
            shell.stack.add_titled(host.root(), Some(id), label);
        }

        body.append(&rail);
        body.append(&shell.stack);
        root.append(&body);

        // —— StatusBar（footer32）——
        let statusbar = gtk4::Box::new(Orientation::Horizontal, 0);
        statusbar.add_css_class("hermitix-statusbar");
        statusbar.set_height_request(crate::theme::STATUSBAR_HEIGHT);
        shell.status_label.set_halign(Align::Start);
        shell.status_label.set_margin_start(16);
        shell.status_label.add_css_class("hermitix-status");
        statusbar.append(&shell.status_label);
        root.append(&statusbar);

        shell.window.set_child(Some(&root));
        shell.bind_nav_events();
        shell
    }

    /// 导航事件：点击 → Stack 切换 + active 样式联动（事件处理样本）。
    fn bind_nav_events(&mut self) {
        let snapshot: Vec<(&str, Button)> = self
            .nav_buttons
            .iter()
            .map(|(id, btn)| (*id, btn.clone()))
            .collect();
        for (id, btn) in &snapshot {
            let stack = self.stack.clone();
            let buttons: Vec<(String, Button)> = snapshot
                .iter()
                .map(|(id, b)| (id.to_string(), b.clone()))
                .collect();
            let id = *id;
            btn.connect_clicked(move |_| {
                stack.set_visible_child_name(id);
                for (other_id, other_btn) in &buttons {
                    if other_id == id {
                        other_btn.add_css_class("active");
                    } else {
                        other_btn.remove_css_class("active");
                    }
                }
            });
        }
    }

    /// 状态栏文案（跨页反馈统一出口；Toast 浮层随 COM-05 批次接入）。
    pub fn set_status(&self, text: &str) {
        self.status_label.set_text(text);
    }

    /// 默认落位「总览」。
    pub fn show_home(&self) {
        self.stack.set_visible_child_name(crate::pages::HOME_ID);
        for (id, btn) in &self.nav_buttons {
            if *id == crate::pages::HOME_ID {
                btn.add_css_class("active");
            }
        }
    }
}

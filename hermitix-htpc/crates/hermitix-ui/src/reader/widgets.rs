// reader submodule rule-22 split 2026-12-07
#[allow(unused_imports)]
use super::types::*;
#[allow(unused_imports)]
use async_channel::Sender;
#[allow(unused_imports)]
use gtk4::prelude::*;
#[allow(unused_imports)]
use gtk4::{gdk, glib};
#[allow(unused_imports)]
use gtk4::{
    Adjustment, Align, Box as GtkBox, Button, Label, ListBox, ListBoxRow, Orientation, Overlay,
    ProgressBar, ScrolledWindow, SpinButton,
};
#[allow(unused_imports)]
use std::cell::{Cell, RefCell};
#[allow(unused_imports)]
use std::rc::Rc;
#[allow(unused_imports)]
use std::sync::{Arc, Mutex};

/// 阅读文本字号 CSS 安装（单提供者实例：build 装一次，后续只换字符串；
/// 显示未就绪时保留下次安装机会——同 ThemeController 口径）。
pub(crate) fn install_text_provider(css: &gtk4::CssProvider, t: &Typography, font_scale: f32) {
    let px = effective_font_size(t, font_scale);
    css.load_from_string(&format!(
        ".hermitix-reader-text {{ font-size: {px}px; line-height: {}; }}",
        t.line_height
    ));
    if let Some(display) = gtk4::gdk::Display::default() {
        gtk4::style_context_add_provider_for_display(
            &display,
            css,
            gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION + 1,
        );
    }
}

// ====== 面板工厂（build 前的自由函数，保 build 线性可读） ======

pub(crate) fn build_toolbar() -> (
    GtkBox,
    Button,
    Button,
    Button,
    Button,
    Button,
    Button,
    Button,
    Button,
) {
    let toolbar = GtkBox::new(Orientation::Horizontal, 6);
    toolbar.add_css_class("hermitix-reader-chrome");
    let make = |label: &str| {
        let button = Button::with_label(label);
        button.add_css_class("hermitix-chip");
        button
    };
    let prev_button = make("上一页");
    let next_button = make("下一页");
    let toc_button = make("目录");
    let bookmark_button = make("书签");
    let aa_button = make("排版");
    let tts_button = make("朗读");
    let night_button = make("夜间");
    let exit_button = make("退出");
    for button in [
        &prev_button,
        &next_button,
        &toc_button,
        &bookmark_button,
        &aa_button,
        &tts_button,
        &night_button,
        &exit_button,
    ] {
        toolbar.append(button);
    }
    (
        toolbar,
        prev_button,
        next_button,
        toc_button,
        bookmark_button,
        aa_button,
        tts_button,
        night_button,
        exit_button,
    )
}

/// 抽屉头（标题 + 动作键 + 收起；显式回传动作键与收起键，免末位子件脆取）。
pub(crate) fn drawer_header(
    title: &str,
    action: Option<&str>,
) -> (GtkBox, Label, Option<Button>, Button) {
    let head = GtkBox::new(Orientation::Horizontal, 8);
    let title_label = Label::new(Some(title));
    title_label.set_halign(Align::Start);
    title_label.add_css_class("hermitix-section-title");
    title_label.set_hexpand(true);
    head.append(&title_label);
    let action_button = action.map(|label| {
        let button = Button::with_label(label);
        button.add_css_class("hermitix-chip");
        head.append(&button);
        button
    });
    let close = Button::with_label("收起");
    close.add_css_class("hermitix-chip");
    head.append(&close);
    (head, title_label, action_button, close)
}

pub(crate) fn build_toc_drawer() -> (GtkBox, ListBox, Label, Button) {
    let drawer = GtkBox::new(Orientation::Vertical, 8);
    drawer.add_css_class("hermitix-reader-drawer");
    drawer.set_width_request(280);
    drawer.set_valign(Align::Fill);
    let (head, _title, _action, close) = drawer_header("目录", None);
    let count = Label::new(Some("尚未打开"));
    count.set_halign(Align::Start);
    count.add_css_class("hermitix-caption");
    let scroll = ScrolledWindow::new();
    scroll.set_vexpand(true);
    scroll.set_hscrollbar_policy(gtk4::PolicyType::Never);
    let list = ListBox::new();
    list.add_css_class("hermitix-list");
    scroll.set_child(Some(&list));
    drawer.append(&head);
    drawer.append(&count);
    drawer.append(&scroll);
    (drawer, list, count, close)
}

pub(crate) fn build_bookmarks_drawer() -> (GtkBox, ListBox, Label, Button, Button) {
    let drawer = GtkBox::new(Orientation::Vertical, 8);
    drawer.add_css_class("hermitix-reader-drawer");
    drawer.set_width_request(320);
    drawer.set_valign(Align::Fill);
    let (head, _title, action, close) = drawer_header("书签", Some("添加"));
    let add = action.expect("书签抽屉头应带添加键");
    let count = Label::new(Some("尚未打开"));
    count.set_halign(Align::Start);
    count.add_css_class("hermitix-caption");
    let scroll = ScrolledWindow::new();
    scroll.set_vexpand(true);
    scroll.set_hscrollbar_policy(gtk4::PolicyType::Never);
    let list = ListBox::new();
    list.add_css_class("hermitix-list");
    scroll.set_child(Some(&list));
    drawer.append(&head);
    drawer.append(&count);
    drawer.append(&scroll);
    (drawer, list, count, add, close)
}

pub(crate) fn build_aa_panel(
    t: Typography,
) -> (GtkBox, SpinButton, SpinButton, SpinButton, [Button; 3]) {
    let panel = GtkBox::new(Orientation::Vertical, 10);
    panel.add_css_class("hermitix-reader-panel");
    panel.set_width_request(320);
    let title = Label::new(Some("排版（Aa）"));
    title.set_halign(Align::Start);
    title.add_css_class("hermitix-section-title");
    panel.append(&title);

    // 旋钮行工厂：标签 + SpinButton（adjustment 持有区间/步长；digits 定展示精度）。
    let knob_row = |label: &str, adjustment: &Adjustment, digits: u32| -> (GtkBox, SpinButton) {
        let row = GtkBox::new(Orientation::Horizontal, 8);
        let name = Label::new(Some(label));
        name.set_halign(Align::Start);
        name.set_width_request(48);
        let spin = SpinButton::new(Some(adjustment), 1.0, digits);
        spin.set_hexpand(true);
        row.append(&name);
        row.append(&spin);
        (row, spin)
    };
    let font_adjustment = Adjustment::new(
        t.font_size as f64,
        FONT_SIZE_MIN as f64,
        FONT_SIZE_MAX as f64,
        1.0,
        4.0,
        0.0,
    );
    let (font_row, font_spin) = knob_row("字号", &font_adjustment, 0);
    panel.append(&font_row);
    let line_adjustment = Adjustment::new(
        t.line_height as f64,
        LINE_HEIGHT_MIN as f64,
        LINE_HEIGHT_MAX as f64,
        0.1,
        0.5,
        0.0,
    );
    let (line_row, line_spin) = knob_row("行距", &line_adjustment, 1);
    panel.append(&line_row);
    let margin_adjustment = Adjustment::new(
        t.margin as f64,
        MARGIN_MIN as f64,
        MARGIN_MAX as f64,
        0.05,
        0.1,
        0.0,
    );
    let (margin_row, margin_spin) = knob_row("边距", &margin_adjustment, 2);
    panel.append(&margin_row);

    let theme_row = GtkBox::new(Orientation::Horizontal, 8);
    let theme_label = Label::new(Some("主题"));
    theme_label.set_halign(Align::Start);
    theme_label.set_width_request(48);
    theme_row.append(&theme_label);
    let theme_chips: [Button; 3] = ReaderTheme::ALL.map(|theme| {
        let chip = Button::with_label(theme.label());
        chip.add_css_class("hermitix-chip");
        chip
    });
    for chip in &theme_chips {
        theme_row.append(chip);
    }
    panel.append(&theme_row);
    (panel, font_spin, line_spin, margin_spin, theme_chips)
}

pub(crate) fn build_tts_panel(
    config: TtsConfig,
) -> (
    GtkBox,
    Label,
    Label,
    Button,
    Button,
    Button,
    Button,
    SpinButton,
    SpinButton,
) {
    let panel = GtkBox::new(Orientation::Vertical, 10);
    panel.add_css_class("hermitix-reader-panel");
    panel.set_width_request(360);
    let title = Label::new(Some("朗读（T）"));
    title.set_halign(Align::Start);
    title.add_css_class("hermitix-section-title");
    panel.append(&title);

    let state_label = Label::new(Some("跟读未开始"));
    state_label.set_halign(Align::Start);
    state_label.add_css_class("hermitix-body");
    panel.append(&state_label);

    let preview_label = Label::new(Some("—"));
    preview_label.set_halign(Align::Start);
    preview_label.set_wrap(true);
    preview_label.add_css_class("hermitix-caption");
    panel.append(&preview_label);

    let buttons_row = GtkBox::new(Orientation::Horizontal, 8);
    let tts_toggle_button = Button::with_label("起播");
    tts_toggle_button.add_css_class("hermitix-btn");
    let tts_prev_button = Button::with_label("上一段");
    tts_prev_button.add_css_class("hermitix-chip");
    let tts_next_button = Button::with_label("下一段");
    tts_next_button.add_css_class("hermitix-chip");
    let tts_stop_button = Button::with_label("停止");
    tts_stop_button.add_css_class("hermitix-chip");
    for button in [
        &tts_toggle_button,
        &tts_prev_button,
        &tts_next_button,
        &tts_stop_button,
    ] {
        buttons_row.append(button);
    }
    panel.append(&buttons_row);

    let rate_adjustment = Adjustment::new(config.rate as f64, 0.5, 2.0, 0.1, 0.5, 0.0);
    let rate_spin = SpinButton::new(Some(&rate_adjustment), 1.0, 1);
    let rate_row = GtkBox::new(Orientation::Horizontal, 8);
    let rate_label = Label::new(Some("语速"));
    rate_label.set_halign(Align::Start);
    rate_label.set_width_request(48);
    rate_row.append(&rate_label);
    rate_row.append(&rate_spin);
    panel.append(&rate_row);

    let volume_adjustment = Adjustment::new(config.volume as f64, 0.0, 1.0, 0.1, 0.2, 0.0);
    let volume_spin = SpinButton::new(Some(&volume_adjustment), 1.0, 1);
    let volume_row = GtkBox::new(Orientation::Horizontal, 8);
    let volume_label = Label::new(Some("音量"));
    volume_label.set_halign(Align::Start);
    volume_label.set_width_request(48);
    volume_row.append(&volume_label);
    volume_row.append(&volume_spin);
    panel.append(&volume_row);

    (
        panel,
        state_label,
        preview_label,
        tts_toggle_button,
        tts_prev_button,
        tts_next_button,
        tts_stop_button,
        rate_spin,
        volume_spin,
    )
}

// ====== 通用列表助手（media.rs 同款：边遍历边摘除 / 计数 / 第 N 子件） ======

pub(crate) fn clear_list(list: &ListBox) {
    let mut child = list.first_child();
    while let Some(widget) = child {
        let next = widget.next_sibling();
        list.remove(&widget);
        child = next;
    }
}

pub(crate) fn count_children(list: &ListBox) -> usize {
    let mut count = 0;
    let mut child = list.first_child();
    while let Some(widget) = child {
        count += 1;
        child = widget.next_sibling();
    }
    count
}

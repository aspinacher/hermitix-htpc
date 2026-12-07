// reader submodule rule-22 split
#[allow(unused_imports)]
use super::types::*;
#[allow(unused_imports)]
use super::widgets::*;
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

impl ReaderPage {
    pub(crate) fn build(context: &ReaderPageContext) -> Self {
        let page = GtkBox::new(Orientation::Vertical, 0);
        page.add_css_class("hermitix-reader");
        page.set_hexpand(true);
        page.set_vexpand(true);

        // —— 阅读面（沉浸表面：章节行 + 文本/段表 + 反馈 + 进度）——
        let content = GtkBox::new(Orientation::Vertical, 10);
        content.add_css_class("hermitix-reader-surface");
        content.set_vexpand(true);
        content.set_hexpand(true);

        let chapter_label = Label::new(None);
        chapter_label.set_halign(Align::Start);
        chapter_label.add_css_class("hermitix-caption");

        let text_label = Label::new(Some("尚未打开书籍"));
        text_label.add_css_class("hermitix-reader-text");
        text_label.set_wrap(true);
        text_label.set_wrap_mode(gtk4::pango::WrapMode::WordChar);
        text_label.set_justify(gtk4::Justification::Fill);
        text_label.set_xalign(0.0);
        text_label.set_yalign(0.0);
        text_label.set_selectable(true);

        let scroll_text = ScrolledWindow::new();
        scroll_text.set_vexpand(true);
        scroll_text.set_hexpand(true);
        scroll_text.set_hscrollbar_policy(gtk4::PolicyType::Never);
        scroll_text.set_child(Some(&text_label));

        let segment_list = ListBox::new();
        segment_list.add_css_class("hermitix-reader-segments");
        segment_list.set_selection_mode(gtk4::SelectionMode::None);
        let scroll_segments = ScrolledWindow::new();
        scroll_segments.set_vexpand(true);
        scroll_segments.set_hexpand(true);
        scroll_segments.set_hscrollbar_policy(gtk4::PolicyType::Never);
        scroll_segments.set_child(Some(&segment_list));
        scroll_segments.set_visible(false);

        let hint = Label::new(None);
        hint.set_halign(Align::Start);
        hint.add_css_class("hermitix-hint");
        hint.set_wrap(true);

        let progress_row = GtkBox::new(Orientation::Horizontal, 8);
        let progress_bar = ProgressBar::new();
        progress_bar.add_css_class("hermitix-reader-progress");
        progress_bar.set_hexpand(true);
        progress_bar.set_show_text(true);
        let progress_label = Label::new(Some("尚未打开"));
        progress_label.set_halign(Align::End);
        progress_label.add_css_class("hermitix-caption");
        progress_row.append(&progress_bar);
        progress_row.append(&progress_label);

        content.append(&chapter_label);
        content.append(&scroll_text);
        content.append(&scroll_segments);
        content.append(&hint);
        content.append(&progress_row);

        // —— 工具栏（默认隐藏；点中段唤出，3s 自动收起）——
        let (
            toolbar,
            prev_button,
            next_button,
            toc_button,
            bookmark_button,
            aa_button,
            tts_button,
            night_button,
            exit_button,
        ) = build_toolbar();

        // —— 目录抽屉 / 书签抽屉 / Aa 面板 / TTS 面板（overlay 单开）——
        let (toc_drawer, toc_list, toc_count_label, toc_close) = build_toc_drawer();
        let (bookmarks_drawer, bookmark_list, bookmark_count_label, bookmark_add, bookmarks_close) =
            build_bookmarks_drawer();
        let initial = Typography::default();
        let (aa_panel, font_spin, line_spin, margin_spin, theme_chips) = build_aa_panel(initial);
        let (
            tts_panel,
            tts_state_label,
            tts_preview_label,
            tts_toggle_button,
            tts_prev_button,
            tts_next_button,
            tts_stop_button,
            rate_spin,
            volume_spin,
        ) = build_tts_panel(TtsConfig::default());
        for panel in [
            &aa_panel,
            &tts_panel,
            &toc_drawer,
            &bookmarks_drawer,
            &toolbar,
        ] {
            panel.set_visible(false);
        }
        aa_panel.set_halign(Align::Center);
        aa_panel.set_valign(Align::End);
        aa_panel.set_margin_bottom(84);
        tts_panel.set_halign(Align::Center);
        tts_panel.set_valign(Align::End);
        tts_panel.set_margin_bottom(84);
        toc_drawer.set_halign(Align::Start);
        bookmarks_drawer.set_halign(Align::End);
        toolbar.set_halign(Align::Center);
        toolbar.set_valign(Align::End);
        toolbar.set_margin_bottom(24);

        let overlay = Overlay::new();
        let main_column = GtkBox::new(Orientation::Vertical, 0);
        main_column.append(&content);
        overlay.set_child(Some(&main_column));
        overlay.add_overlay(&toc_drawer);
        overlay.add_overlay(&bookmarks_drawer);
        overlay.add_overlay(&aa_panel);
        overlay.add_overlay(&tts_panel);
        overlay.add_overlay(&toolbar);
        page.append(&overlay);

        // —— 异步桥通道：sender 存档于页（每请求克隆）；receiver 回合主循环 ——
        let (events_sender, receiver) = async_channel::bounded::<ReaderEvent>(1);

        // 文本字号 CSS 单提供者：build 时安装一次，后续只换字符串。
        let text_css = Rc::new(gtk4::CssProvider::new());
        install_text_provider(&text_css, &initial, context.font_scale);

        let reader = Self {
            page,
            content,
            chapter_label,
            text_label,
            scroll_text,
            segment_list,
            scroll_segments,
            hint,
            progress_bar,
            progress_label,
            toolbar,
            prev_button,
            next_button,
            toc_button,
            bookmark_button,
            aa_button,
            tts_button,
            night_button,
            exit_button,
            toc_drawer,
            toc_list,
            toc_count_label,
            bookmarks_drawer,
            bookmark_list,
            bookmark_count_label,
            aa_panel,
            font_spin,
            line_spin,
            margin_spin,
            theme_chips,
            tts_panel,
            tts_state_label,
            tts_preview_label,
            tts_toggle_button,
            tts_prev_button,
            tts_next_button,
            tts_stop_button,
            rate_spin,
            volume_spin,
            pages: Rc::new(RefCell::new(Vec::new())),
            chapter_starts: Rc::new(RefCell::new(Vec::new())),
            toc: Rc::new(RefCell::new(Vec::new())),
            position: Rc::new(RefCell::new(ReadingPosition {
                book_id: String::new(),
                page: 1,
                total_pages: None,
            })),
            typography: Rc::new(RefCell::new(initial)),
            font_scale: Rc::new(Cell::new(context.font_scale)),
            bookmarks: Rc::new(RefCell::new(Vec::new())),
            segments: Rc::new(RefCell::new(Vec::new())),
            tts_view: Rc::new(RefCell::new(TtsView::default())),
            tts_config: Rc::new(RefCell::new(TtsConfig::default())),
            suppress_knob: Rc::new(Cell::new(false)),
            hide_source: Rc::new(RefCell::new(None)),
            repaginate_source: Rc::new(RefCell::new(None)),
            text_css,
            events_sender,
            context: context.clone(),
        };
        Self::wire(&reader, &toc_close, &bookmark_add, &bookmarks_close);
        reader.apply_theme_class();
        reader.sync_aa_panel();
        reader.render_toc();
        reader.render_bookmarks();
        reader.render_progress();
        reader.sync_tts_panel();

        // 事件回合：每请求一个终态（RT-4 桥同 bounded(1) 纪律：GTK 线程禁
        // 连续 send_blocking 满槽投递——D-C-13 同款互锁坑，冒烟接力走定时器）。
        let page_for_events = reader.clone();
        glib::spawn_future_local(async move {
            while let Ok(event) = receiver.recv().await {
                page_for_events.apply_event(event);
            }
        });
        reader
    }
}

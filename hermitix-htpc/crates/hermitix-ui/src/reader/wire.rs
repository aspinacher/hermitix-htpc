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
    /// 信号接线（build 之后 Self 完整，闭包一律克隆页句柄）。
    pub(crate) fn wire(
        &self,
        toc_close: &Button,
        _bookmark_add: &Button,
        bookmarks_close: &Button,
    ) {
        self.hint
            .set_text("打开书籍后开始阅读；点屏幕左右缘翻页，点中段唤出工具栏（3s 自动收起）。");

        let for_prev = self.clone();
        self.prev_button.connect_clicked(move |_| {
            for_prev.turn(PageTurn::Prev);
        });
        let for_next = self.clone();
        self.next_button.connect_clicked(move |_| {
            for_next.turn(PageTurn::Next);
        });
        let for_toc = self.clone();
        self.toc_button.connect_clicked(move |_| {
            for_toc.toggle_panel(ReaderPanel::Toc);
        });
        let for_bookmarks = self.clone();
        self.bookmark_button.connect_clicked(move |_| {
            for_bookmarks.toggle_panel(ReaderPanel::Bookmarks);
        });
        let for_aa = self.clone();
        self.aa_button.connect_clicked(move |_| {
            for_aa.toggle_panel(ReaderPanel::Aa);
        });
        let for_tts = self.clone();
        self.tts_button.connect_clicked(move |_| {
            for_tts.toggle_panel(ReaderPanel::Tts);
        });
        let for_night = self.clone();
        self.night_button.connect_clicked(move |_| {
            for_night.toggle_night();
        });
        let for_exit = self.clone();
        self.exit_button.connect_clicked(move |_| {
            (for_exit.context.on_exit)();
        });
        let for_toc_close = self.clone();
        toc_close.connect_clicked(move |_| {
            for_toc_close.close_panels();
        });
        let for_bookmarks_close = self.clone();
        bookmarks_close.connect_clicked(move |_| {
            for_bookmarks_close.close_panels();
        });
        let for_bookmark_add = self.clone();
        _bookmark_add.connect_clicked(move |_| {
            for_bookmark_add.add_bookmark();
        });

        // Aa 四旋钮（客户端钳制先行；重排防抖后请求 app）。
        let for_font = self.clone();
        self.font_spin.connect_value_changed(move |spin| {
            for_font.on_font_changed(spin.value() as f32);
        });
        let for_line = self.clone();
        self.line_spin.connect_value_changed(move |spin| {
            for_line.on_line_height_changed(spin.value() as f32);
        });
        let for_margin = self.clone();
        self.margin_spin.connect_value_changed(move |spin| {
            for_margin.on_margin_changed(spin.value() as f32);
        });
        // zip 收编（D-UI-02）：chips 与 ALL 同源同长（build 时 ALL.map 生成），
        // zip 截断语义令两表一旦漂移也不越界 panic——比裸索引多一层漂移防护。
        for (chip, theme) in self.theme_chips.iter().zip(ReaderTheme::ALL) {
            let for_chip = self.clone();
            chip.connect_clicked(move |_| {
                for_chip.apply_typography(Typography {
                    theme,
                    ..*for_chip.typography.borrow()
                });
            });
        }

        // TTS 两旋钮（视图态；随 TtsStart 载荷交 app 持久化）。
        let for_rate = self.clone();
        self.rate_spin.connect_value_changed(move |spin| {
            for_rate.on_rate_changed(spin.value() as f32);
        });
        let for_volume = self.clone();
        self.volume_spin.connect_value_changed(move |spin| {
            for_volume.on_volume_changed(spin.value() as f32);
        });
        let for_toggle = self.clone();
        self.tts_toggle_button.connect_clicked(move |_| {
            for_toggle.submit_tts_toggle();
        });
        let for_tts_prev = self.clone();
        self.tts_prev_button.connect_clicked(move |_| {
            for_tts_prev.request(ReaderRequest::TtsPrev);
        });
        let for_tts_next = self.clone();
        self.tts_next_button.connect_clicked(move |_| {
            for_tts_next.request(ReaderRequest::TtsNext);
        });
        let for_tts_stop = self.clone();
        self.tts_stop_button.connect_clicked(move |_| {
            for_tts_stop.request(ReaderRequest::TtsStop);
        });

        // 边缘点击翻页（BOO-13 三输入之一；音量键归 app 层 D-RT-03）。
        let gesture = gtk4::GestureClick::new();
        let content_for_tap = self.content.clone();
        let page_for_tap = self.clone();
        gesture.connect_pressed(move |_, _, x, _| {
            let width = content_for_tap.width().max(0) as f32;
            let ratio = if width > 0.0 { x as f32 / width } else { 0.5 };
            match edge_action(ratio) {
                EdgeAction::Prev => page_for_tap.turn(PageTurn::Prev),
                EdgeAction::Next => page_for_tap.turn(PageTurn::Next),
                EdgeAction::Center => page_for_tap.toggle_toolbar(),
            }
        });
        self.content.add_controller(gesture);

        // 键盘翻页/夜间/跟读/面板（BOO-13 三输入之二；Escape 归壳层窗级）。
        let key = gtk4::EventControllerKey::new();
        key.set_propagation_phase(gtk4::PropagationPhase::Capture);
        let page_for_key = self.clone();
        key.connect_key_pressed(move |_, key, _, _| {
            let handled = match key {
                gdk::Key::Left | gdk::Key::Up | gdk::Key::Page_Up => {
                    page_for_key.turn(PageTurn::Prev);
                    true
                }
                gdk::Key::Right | gdk::Key::Down | gdk::Key::Page_Down | gdk::Key::space => {
                    page_for_key.turn(PageTurn::Next);
                    true
                }
                gdk::Key::n | gdk::Key::N => {
                    page_for_key.toggle_night();
                    true
                }
                gdk::Key::t | gdk::Key::T => {
                    page_for_key.submit_tts_toggle();
                    true
                }
                gdk::Key::a | gdk::Key::A => {
                    page_for_key.toggle_panel(ReaderPanel::Aa);
                    true
                }
                gdk::Key::b | gdk::Key::B => {
                    page_for_key.toggle_panel(ReaderPanel::Bookmarks);
                    true
                }
                gdk::Key::c | gdk::Key::C => {
                    page_for_key.toggle_panel(ReaderPanel::Toc);
                    true
                }
                _ => false,
            };
            if handled {
                glib::Propagation::Stop
            } else {
                glib::Propagation::Proceed
            }
        });
        self.page.add_controller(key);

        // 首帧布局后视口已知：补一次文本度量与重排使能（FM-BOO-12 ≤1s 生效）。
        let page_for_map = self.clone();
        self.page.connect_map(move |_| {
            page_for_map.apply_text_metrics();
        });
    }
}

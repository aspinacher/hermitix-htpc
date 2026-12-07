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
    pub(crate) fn apply_event(&self, event: ReaderEvent) {
        match event {
            ReaderEvent::Loaded(book) => {
                let total = book.pages.len() as i64;
                *self.pages.borrow_mut() = book.pages;
                *self.chapter_starts.borrow_mut() = book.chapter_starts;
                *self.toc.borrow_mut() = book.toc;
                *self.position.borrow_mut() = book.position;
                *self.typography.borrow_mut() = book.typography;
                *self.bookmarks.borrow_mut() = book.bookmarks;
                // 段边界纪律：切书重建跟读会话（禁跨书/跨页续播）。
                self.tts_view.borrow_mut().reset();
                self.tts_preview_label.set_text("—");
                let title_line = match book.author.as_deref() {
                    Some(author) if !author.trim().is_empty() => {
                        format!("《{}》· {}", book.title, author)
                    }
                    _ => format!("《{}》", book.title),
                };
                self.hint
                    .set_text(&format!("已打开：{title_line}（共 {total} 页）"));
                self.apply_theme_class();
                self.sync_aa_panel();
                self.render_toc();
                self.render_bookmarks();
                self.render_current_page();
                self.sync_tts_panel();
                // 首排补发：开书时视口未布局——Loaded 携空页表（不发明尺寸），
                // 布局已知后补一次防抖重排回填真页表（FM-BOO-12 位置保持；
                // 未开书/smoke 注入态 book_id 空时 send_repaginate 内部短路）。
                self.schedule_repaginate();
            }
            ReaderEvent::LayoutChanged {
                pages,
                chapter_starts,
                position,
            } => {
                *self.pages.borrow_mut() = pages;
                *self.chapter_starts.borrow_mut() = chapter_starts;
                *self.position.borrow_mut() = position.clone();
                self.tts_view.borrow_mut().reset();
                self.tts_preview_label.set_text("—");
                self.render_current_page();
                self.sync_tts_panel();
                self.hint
                    .set_text(&format!("排版已生效（位置保持在第 {} 页）", position.page));
            }
            ReaderEvent::ProgressSaved { .. } => {
                // 本地视图态早已推进；回执不刷反馈（防每翻一页一行噪）。
            }
            ReaderEvent::BookmarksChanged { bookmarks } => {
                *self.bookmarks.borrow_mut() = bookmarks;
                self.render_bookmarks();
                self.hint.set_text("书签已更新");
            }
            ReaderEvent::TtsStateChanged {
                state,
                segment_index,
                segment_count,
                current_segment,
            } => {
                *self.tts_view.borrow_mut() = TtsView {
                    state,
                    segment_index,
                    segment_count,
                };
                self.tts_preview_label
                    .set_text(current_segment.as_deref().unwrap_or("—"));
                self.render_segments();
                self.sync_tts_panel();
            }
            ReaderEvent::Failed { request, message } => {
                self.hint.set_text(&reader_feedback(&request, &message));
            }
        }
    }

    pub(crate) fn render_current_page(&self) {
        let position = self.position.borrow().clone();
        // 借用域收窄为块：克隆出 owned 文本/章题，禁持 Ref 调用其余渲染。
        let (text, chapter) = {
            let pages = self.pages.borrow();
            let index = (position.page.max(1) as usize).saturating_sub(1);
            match pages.get(index) {
                Some(view) => (view.text.clone(), format!("第 {} 章", view.chapter + 1)),
                None => (String::new(), "—".to_string()),
            }
        };
        self.text_label.set_text(&text);
        self.chapter_label.set_text(&chapter);
        *self.segments.borrow_mut() = split_segments(&text);
        self.render_segments();
        self.render_progress();
        self.apply_text_metrics();
    }

    /// 段表渲染（跟读态=段列表+高亮；Idle=整页文本）。
    pub(crate) fn render_segments(&self) {
        clear_list(&self.segment_list);
        let view = *self.tts_view.borrow();
        if view.state == ReaderTtsState::Idle {
            self.scroll_segments.set_visible(false);
            self.scroll_text.set_visible(true);
            return;
        }
        self.scroll_text.set_visible(false);
        self.scroll_segments.set_visible(true);
        let segments = self.segments.borrow().clone();
        for (index, segment) in segments.iter().enumerate() {
            let label = Label::new(Some(segment));
            label.add_css_class("hermitix-reader-text");
            label.set_wrap(true);
            label.set_xalign(0.0);
            label.set_halign(Align::Start);
            if view.state == ReaderTtsState::Speaking && index == view.segment_index {
                label.add_css_class("hermitix-reader-highlight");
            }
            let row = ListBoxRow::new();
            row.set_selectable(false);
            row.set_child(Some(&label));
            self.segment_list.append(&row);
        }
    }

    pub(crate) fn render_progress(&self) {
        let position = self.position.borrow().clone();
        let percent = page_percent(&position);
        self.progress_bar.set_fraction(percent as f64 / 100.0);
        self.progress_bar.set_text(Some(&format!("{percent}%")));
        self.progress_label.set_text(&format_progress_line(
            position.page,
            position.total_pages,
            percent,
        ));
    }

    pub(crate) fn render_toc(&self) {
        clear_list(&self.toc_list);
        let toc = self.toc.borrow().clone();
        for entry in toc.iter() {
            let item = GtkBox::new(Orientation::Horizontal, 8);
            item.set_margin_start(8);
            item.set_margin_end(8);
            item.set_margin_top(4);
            item.set_margin_bottom(4);
            let label = Label::new(Some(&entry.label));
            label.set_halign(Align::Start);
            label.set_hexpand(true);
            label.add_css_class("hermitix-body");
            let chapter = Label::new(Some(&format!("第 {} 章", entry.chapter + 1)));
            chapter.set_halign(Align::End);
            chapter.add_css_class("hermitix-caption");
            item.append(&label);
            item.append(&chapter);
            let gesture = gtk4::GestureClick::new();
            let page_for_click = self.clone();
            let chapter_index = entry.chapter;
            gesture.connect_pressed(move |_, _, _, _| {
                page_for_click.go_to_chapter(chapter_index);
            });
            item.add_controller(gesture);
            let row = ListBoxRow::new();
            row.set_selectable(false);
            row.set_child(Some(&item));
            self.toc_list.append(&row);
        }
        self.toc_count_label.set_text(&if toc.is_empty() {
            "本书无目录".to_string()
        } else {
            format!("共 {} 项目录", toc.len())
        });
    }

    pub(crate) fn render_bookmarks(&self) {
        clear_list(&self.bookmark_list);
        let rows = self.bookmarks.borrow().clone();
        for (index, row_data) in rows.iter().enumerate() {
            let item = GtkBox::new(Orientation::Horizontal, 6);
            item.set_margin_start(8);
            item.set_margin_end(8);
            item.set_margin_top(4);
            item.set_margin_bottom(4);
            let label = Label::new(Some(&bookmark_line(row_data)));
            label.set_halign(Align::Start);
            label.set_hexpand(true);
            label.set_wrap(true);
            label.add_css_class("hermitix-body");
            let jump = Button::with_label("跳转");
            jump.add_css_class("hermitix-chip");
            let remove = Button::with_label("删除");
            remove.add_css_class("hermitix-chip");
            let page_for_jump = self.clone();
            jump.connect_clicked(move |_| {
                page_for_jump.jump_bookmark_at(index);
            });
            let page_for_remove = self.clone();
            remove.connect_clicked(move |_| {
                page_for_remove.remove_bookmark_at(index);
            });
            item.append(&label);
            item.append(&jump);
            item.append(&remove);
            let row = ListBoxRow::new();
            row.set_selectable(false);
            row.set_child(Some(&item));
            self.bookmark_list.append(&row);
        }
        self.bookmark_count_label.set_text(&if rows.is_empty() {
            "暂无书签（阅读中点「书签」添加）".to_string()
        } else {
            format!("共 {} 枚书签", rows.len())
        });
    }

    pub(crate) fn sync_tts_panel(&self) {
        let view = *self.tts_view.borrow();
        self.tts_state_label.set_text(&format_tts_line(
            view.state,
            view.segment_index,
            view.segment_count,
        ));
        let (label, toggle_sensitive, prev_sensitive, next_sensitive, stop_sensitive) =
            match view.state {
                ReaderTtsState::Idle => ("起播", true, false, false, false),
                ReaderTtsState::Speaking => ("暂停", true, true, true, true),
                ReaderTtsState::Paused => ("恢复", true, true, true, true),
                ReaderTtsState::Finished => ("重播", true, true, true, true),
            };
        self.tts_toggle_button.set_label(label);
        self.tts_toggle_button.set_sensitive(toggle_sensitive);
        self.tts_prev_button.set_sensitive(prev_sensitive);
        self.tts_next_button.set_sensitive(next_sensitive);
        self.tts_stop_button.set_sensitive(stop_sensitive);
        let config = *self.tts_config.borrow();
        self.suppress_knob.set(true);
        self.rate_spin.set_value(config.rate as f64);
        self.volume_spin.set_value(config.volume as f64);
        self.suppress_knob.set(false);
    }
}

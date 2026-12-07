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
    pub(crate) fn request(&self, request: ReaderRequest) {
        (self.context.on_request)(request, self.events_sender.clone());
    }

    /// 翻页（边界沉默：can_turn 前置；翻页即重建跟读会话——禁跨页续播）。
    pub(crate) fn turn(&self, turn: PageTurn) {
        let current = self.position.borrow().clone();
        if !can_turn(&current, turn) {
            return;
        }
        *self.position.borrow_mut() = turn_page(&current, turn);
        self.tts_view.borrow_mut().reset();
        self.tts_preview_label.set_text("—");
        self.render_current_page();
        self.sync_tts_panel();
        self.request_save_progress();
        self.schedule_hide();
    }

    /// 媒体键分发（批次 RT-6：音量键翻页 + 媒体键 TTS 段导航；媒体键钩子
    /// 回合主循环后经此入口，与方向键/边缘点击同路）。
    ///
    /// - PageNext/PagePrev → `turn`（边界沉默 + 翻页即重置跟读会话禁跨页续播）；
    /// - TtsNext/TtsPrev/TtsStop → `request`（域层 D3 门控：Idle no-op，禁媒体键
    ///   绕过 T 键起播跳首段）；
    /// - TtsToggle → `submit_tts_toggle`（Speaking↔Paused 切换；Idle/Finished
    ///   起播本页，与 T 键完全同语义）。
    pub(crate) fn handle_media_key(&self, action: crate::media_key::MediaKeyAction) {
        use crate::media_key::MediaKeyAction;
        match action {
            MediaKeyAction::PageNext => self.turn(PageTurn::Next),
            MediaKeyAction::PagePrev => self.turn(PageTurn::Prev),
            MediaKeyAction::TtsToggle => self.submit_tts_toggle(),
            MediaKeyAction::TtsStop => self.request(ReaderRequest::TtsStop),
            MediaKeyAction::TtsNext => self.request(ReaderRequest::TtsNext),
            MediaKeyAction::TtsPrev => self.request(ReaderRequest::TtsPrev),
        }
    }

    /// 跳页（书签/目录跳转；越界钳；同点 no-op）。
    pub(crate) fn jump_to_page(&self, page: i64) {
        let mut next = self.position.borrow().clone();
        let target = match next.total_pages {
            Some(total) if total >= 1 => page.clamp(1, total),
            _ => page.max(1),
        };
        if target == next.page {
            return;
        }
        next.page = target;
        *self.position.borrow_mut() = next;
        self.tts_view.borrow_mut().reset();
        self.tts_preview_label.set_text("—");
        self.render_current_page();
        self.sync_tts_panel();
        self.request_save_progress();
    }

    pub(crate) fn go_to_chapter(&self, chapter: usize) {
        if let Some(page) = chapter_first_page(&self.chapter_starts.borrow(), chapter) {
            self.jump_to_page(page);
        }
        self.close_panels();
    }

    pub(crate) fn request_save_progress(&self) {
        let position = self.position.borrow().clone();
        if position.book_id.is_empty() {
            return;
        }
        let percent = page_percent(&position);
        let token = page_position_token(position.page);
        self.request(ReaderRequest::SaveProgress {
            book_id: position.book_id,
            position: token,
            percent,
        });
    }

    pub(crate) fn toggle_toolbar(&self) {
        if self.toolbar.is_visible() {
            self.hide_toolbar_now();
        } else {
            self.show_toolbar();
        }
    }

    pub(crate) fn show_toolbar(&self) {
        self.toolbar.set_visible(true);
        self.schedule_hide();
    }

    pub(crate) fn hide_toolbar_now(&self) {
        remove_pending_source(&self.hide_source);
        self.toolbar.set_visible(false);
    }

    /// 工具栏续期（任何活跃交互重置 3s 计时）。
    pub(crate) fn schedule_hide(&self) {
        remove_pending_source(&self.hide_source);
        let page = self.clone();
        let id = glib::timeout_add_local_once(
            std::time::Duration::from_millis(TOOLBAR_AUTO_HIDE_MS),
            move || {
                page.toolbar.set_visible(false);
            },
        );
        *self.hide_source.borrow_mut() = Some(id);
    }

    /// 面板单开切换（再点目标=收起；点别的=切换）。
    pub(crate) fn toggle_panel(&self, which: ReaderPanel) {
        let target_open = match which {
            ReaderPanel::Toc => self.toc_drawer.is_visible(),
            ReaderPanel::Bookmarks => self.bookmarks_drawer.is_visible(),
            ReaderPanel::Aa => self.aa_panel.is_visible(),
            ReaderPanel::Tts => self.tts_panel.is_visible(),
        };
        self.close_panels();
        if !target_open {
            match which {
                ReaderPanel::Toc => self.toc_drawer.set_visible(true),
                ReaderPanel::Bookmarks => self.bookmarks_drawer.set_visible(true),
                ReaderPanel::Aa => self.aa_panel.set_visible(true),
                ReaderPanel::Tts => self.tts_panel.set_visible(true),
            }
        }
        self.schedule_hide();
    }

    pub(crate) fn close_panels(&self) {
        self.toc_drawer.set_visible(false);
        self.bookmarks_drawer.set_visible(false);
        self.aa_panel.set_visible(false);
        self.tts_panel.set_visible(false);
    }

    // —— 排版四旋钮（视图态本地化；D-RT-02）——

    pub(crate) fn on_font_changed(&self, value: f32) {
        if self.suppress_knob.get() {
            return;
        }
        let next = normalize_typography(Typography {
            font_size: value,
            ..*self.typography.borrow()
        });
        self.apply_typography(next);
    }

    pub(crate) fn on_line_height_changed(&self, value: f32) {
        if self.suppress_knob.get() {
            return;
        }
        let next = normalize_typography(Typography {
            line_height: value,
            ..*self.typography.borrow()
        });
        self.apply_typography(next);
    }

    pub(crate) fn on_margin_changed(&self, value: f32) {
        if self.suppress_knob.get() {
            return;
        }
        let next = normalize_typography(Typography {
            margin: value,
            ..*self.typography.borrow()
        });
        self.apply_typography(next);
    }

    pub(crate) fn apply_typography(&self, next: Typography) {
        *self.typography.borrow_mut() = next;
        self.apply_theme_class();
        self.apply_text_metrics();
        self.sync_aa_panel();
        self.schedule_repaginate();
    }

    pub(crate) fn toggle_night(&self) {
        let current = self.typography.borrow().theme;
        let next = normalize_typography(Typography {
            theme: night_toggle(current),
            ..*self.typography.borrow()
        });
        self.apply_typography(next);
        if next.theme == ReaderTheme::Dark {
            self.hint.set_text("已切换夜间（深色）主题");
        } else {
            self.hint.set_text("已退出夜间主题");
        }
    }

    pub(crate) fn apply_theme_class(&self) {
        for class in [
            "hermitix-reader-light",
            "hermitix-reader-dark",
            "hermitix-reader-sepia",
        ] {
            self.content.remove_css_class(class);
        }
        let class = match self.typography.borrow().theme {
            ReaderTheme::Light => "hermitix-reader-light",
            ReaderTheme::Dark => "hermitix-reader-dark",
            ReaderTheme::Sepia => "hermitix-reader-sepia",
        };
        self.content.add_css_class(class);
    }

    /// 文本度量（字号 CSS + 边距knob 的像素边）；行距 knob 进 CSS 供真实
    /// 排版接入后生效（P-BOO-12：v1 字符估算不渲染行距，只影响分页预算）。
    pub(crate) fn apply_text_metrics(&self) {
        let t = *self.typography.borrow();
        let px = effective_font_size(&t, self.font_scale.get());
        self.text_css.load_from_string(&format!(
            ".hermitix-reader-text {{ font-size: {px}px; line-height: {}; }}",
            t.line_height
        ));
        let width = self.scroll_text.width().max(0);
        let margin_px = ((t.margin * width as f32).round() as i32).max(0);
        self.text_label.set_margin_start(margin_px);
        self.text_label.set_margin_end(margin_px);
        self.segment_list.set_margin_start(margin_px);
        self.segment_list.set_margin_end(margin_px);
    }

    pub(crate) fn sync_aa_panel(&self) {
        let t = *self.typography.borrow();
        self.suppress_knob.set(true);
        self.font_spin.set_value(t.font_size as f64);
        self.line_spin.set_value(t.line_height as f64);
        self.margin_spin.set_value(t.margin as f64);
        self.suppress_knob.set(false);
        for (chip, theme) in self.theme_chips.iter().zip(ReaderTheme::ALL) {
            if theme == t.theme {
                chip.add_css_class("active");
            } else {
                chip.remove_css_class("active");
            }
        }
    }

    pub(crate) fn schedule_repaginate(&self) {
        remove_pending_source(&self.repaginate_source);
        let page = self.clone();
        let id = glib::timeout_add_local_once(
            std::time::Duration::from_millis(REPAGINATE_DEBOUNCE_MS),
            move || {
                page.send_repaginate();
            },
        );
        *self.repaginate_source.borrow_mut() = Some(id);
    }

    pub(crate) fn send_repaginate(&self) {
        let book_id = self.position.borrow().book_id.clone();
        if book_id.is_empty() {
            return;
        }
        let width = self.scroll_text.width().max(0) as f32;
        let height = self.scroll_text.height().max(0) as f32;
        if width < 1.0 || height < 1.0 {
            // 未布局（视口未探测）：不发明尺寸，等 map 后由用户下次交互补发。
            return;
        }
        self.request(ReaderRequest::Repaginate {
            book_id,
            typography: *self.typography.borrow(),
            font_scale: self.font_scale.get(),
            viewport: Viewport {
                width_px: width,
                height_px: height,
            },
        });
    }

    // —— TTS 跟读面板（BOO-14 播放非生成：出声归 app 侧）——

    pub(crate) fn on_rate_changed(&self, value: f32) {
        if self.suppress_knob.get() {
            return;
        }
        *self.tts_config.borrow_mut() = normalize_config(TtsConfig {
            rate: value,
            ..*self.tts_config.borrow()
        });
    }

    pub(crate) fn on_volume_changed(&self, value: f32) {
        if self.suppress_knob.get() {
            return;
        }
        *self.tts_config.borrow_mut() = normalize_config(TtsConfig {
            volume: value,
            ..*self.tts_config.borrow()
        });
    }

    pub(crate) fn submit_tts_toggle(&self) {
        match self.tts_view.borrow().state {
            ReaderTtsState::Speaking => self.request(ReaderRequest::TtsPause),
            ReaderTtsState::Paused => self.request(ReaderRequest::TtsResume),
            ReaderTtsState::Idle | ReaderTtsState::Finished => {
                if self.segments.borrow().is_empty() {
                    self.hint.set_text("本页无可朗读文本");
                    return;
                }
                self.request(ReaderRequest::TtsStart {
                    page_text: self.page_text(),
                    config: *self.tts_config.borrow(),
                });
            }
        }
    }

    // —— 书签抽屉（本地累积；属主键由上下文携带）——

    pub(crate) fn add_bookmark(&self) {
        if current_user_id(&self.context.user_id).is_none() {
            self.hint.set_text("未登录：书签属主不可判定，请先登录");
            return;
        }
        let position = self.position.borrow().clone();
        if position.book_id.is_empty() {
            self.hint.set_text("尚未打开书籍");
            return;
        }
        self.request(ReaderRequest::AddBookmark {
            book_id: position.book_id,
            position: page_position_token(position.page),
        });
    }

    pub(crate) fn remove_bookmark_at(&self, index: usize) {
        if let Some(row) = self.bookmarks.borrow().get(index) {
            self.request(ReaderRequest::RemoveBookmark { id: row.id.clone() });
        }
    }

    pub(crate) fn jump_bookmark_at(&self, index: usize) {
        let row = self.bookmarks.borrow().get(index).cloned();
        let Some(row) = row else {
            return;
        };
        match row.position.as_deref().and_then(parse_page_position) {
            Some(page) => self.jump_to_page(page),
            None => self.hint.set_text("该书签位置为不透明串，不可解析为页号"),
        }
    }
}

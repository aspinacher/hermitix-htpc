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

#[allow(dead_code)]
impl ReaderPage {
    /// 冒烟注入：模拟一次 Loaded（绕过桥，直接渲染）。
    pub(crate) fn inject_loaded(&self, book: LoadedBook) {
        self.apply_event(ReaderEvent::Loaded(book));
    }

    /// 冒烟注入：跟读态回传（app 桥轮询 SpeechOutput 后的回合形态）。
    pub(crate) fn inject_tts_state(
        &self,
        state: ReaderTtsState,
        segment_index: usize,
        segment_count: usize,
        current_segment: Option<String>,
    ) {
        self.apply_event(ReaderEvent::TtsStateChanged {
            state,
            segment_index,
            segment_count,
            current_segment,
        });
    }

    pub(crate) fn feedback_text(&self) -> String {
        self.hint.text().to_string()
    }

    pub(crate) fn page_text(&self) -> String {
        self.text_label.text().to_string()
    }

    pub(crate) fn page_number(&self) -> i64 {
        self.position.borrow().page
    }

    pub(crate) fn total_pages(&self) -> Option<i64> {
        self.position.borrow().total_pages
    }

    pub(crate) fn progress_fraction(&self) -> f64 {
        self.progress_bar.fraction()
    }

    pub(crate) fn progress_line(&self) -> String {
        self.progress_label.text().to_string()
    }

    pub(crate) fn toolbar_visible(&self) -> bool {
        self.toolbar.is_visible()
    }

    /// 模拟屏幕点击（归一 x：0=左缘翻上页 / 1=右缘翻下页 / 0.5=唤工具栏）。
    pub(crate) fn simulate_tap(&self, x_ratio: f32) {
        match edge_action(x_ratio) {
            EdgeAction::Prev => self.turn(PageTurn::Prev),
            EdgeAction::Next => self.turn(PageTurn::Next),
            EdgeAction::Center => self.toggle_toolbar(),
        }
    }

    pub(crate) fn activate_prev(&self) {
        self.prev_button.emit_clicked();
    }

    pub(crate) fn activate_next(&self) {
        self.next_button.emit_clicked();
    }

    pub(crate) fn activate_night(&self) {
        self.night_button.emit_clicked();
    }

    pub(crate) fn current_theme(&self) -> ReaderTheme {
        self.typography.borrow().theme
    }

    pub(crate) fn aa_open(&self) -> bool {
        self.aa_panel.is_visible()
    }

    pub(crate) fn toc_open(&self) -> bool {
        self.toc_drawer.is_visible()
    }

    pub(crate) fn bookmarks_open(&self) -> bool {
        self.bookmarks_drawer.is_visible()
    }

    pub(crate) fn tts_panel_open(&self) -> bool {
        self.tts_panel.is_visible()
    }

    pub(crate) fn activate_aa(&self) {
        self.aa_button.emit_clicked();
    }

    pub(crate) fn activate_toc(&self) {
        self.toc_button.emit_clicked();
    }

    pub(crate) fn activate_bookmarks(&self) {
        self.bookmark_button.emit_clicked();
    }

    pub(crate) fn activate_tts_panel(&self) {
        self.tts_button.emit_clicked();
    }

    /// 冒烟设字号（走真旋钮路径：set_value → value_changed → 钳制生效）。
    pub(crate) fn set_font_size(&self, px: f32) {
        self.font_spin.set_value(px as f64);
    }

    pub(crate) fn set_line_height(&self, value: f32) {
        self.line_spin.set_value(value as f64);
    }

    pub(crate) fn set_margin(&self, ratio: f32) {
        self.margin_spin.set_value(ratio as f64);
    }

    pub(crate) fn typography_snapshot(&self) -> Typography {
        *self.typography.borrow()
    }

    pub(crate) fn effective_font_px(&self) -> f32 {
        effective_font_size(&self.typography.borrow(), self.font_scale.get())
    }

    /// 阅读页当期全局字号档（外观四档 0.9/1.0/1.25/1.5；构期快照 + P-RT-20
    /// 起运行期同步：壳层外观变更经 `set_font_scale` 推达本页并触发布局重排）。
    pub(crate) fn font_scale_value(&self) -> f32 {
        self.font_scale.get()
    }

    /// P-RT-20：运行期全局字号档同步（壳层外观设置变更 → 本口 → Cell 更新 +
    /// 文本度量 CSS 重载 + 防抖重排请求）。构期快照在「登录/外观变更发生在壳层
    /// 构造之后」的场景永久失效（D-RT-14 同族教训：静态快照须让位运行期推达），
    /// 本口即运行期推达收口。同值空转；无效输入（非正/非有限）保守不动现有排版
    /// （域源为编译期闭集，无效档不可达，禁发明默认值兜底）。
    pub(crate) fn set_font_scale(&self, font_scale: f32) {
        if !font_scale.is_finite() || font_scale <= 0.0 {
            return;
        }
        if self.font_scale.get() == font_scale {
            return;
        }
        self.font_scale.set(font_scale);
        self.apply_text_metrics();
        self.schedule_repaginate();
    }

    pub(crate) fn activate_tts_toggle(&self) {
        self.tts_toggle_button.emit_clicked();
    }

    pub(crate) fn activate_tts_prev(&self) {
        self.tts_prev_button.emit_clicked();
    }

    pub(crate) fn activate_tts_next(&self) {
        self.tts_next_button.emit_clicked();
    }

    pub(crate) fn activate_tts_stop(&self) {
        self.tts_stop_button.emit_clicked();
    }

    pub(crate) fn tts_state(&self) -> ReaderTtsState {
        self.tts_view.borrow().state
    }

    /// 跟读高亮索引（仅 Speaking 态有值——UI 高亮唯一依据）。
    pub(crate) fn tts_highlight(&self) -> Option<usize> {
        let view = *self.tts_view.borrow();
        (view.state == ReaderTtsState::Speaking).then_some(view.segment_index)
    }

    pub(crate) fn tts_segment_count(&self) -> usize {
        self.tts_view.borrow().segment_count
    }

    pub(crate) fn tts_toggle_label(&self) -> String {
        self.tts_toggle_button
            .label()
            .map(|label| label.to_string())
            .unwrap_or_default()
    }

    pub(crate) fn tts_preview_text(&self) -> String {
        self.tts_preview_label.text().to_string()
    }

    pub(crate) fn toc_count(&self) -> usize {
        count_children(&self.toc_list)
    }

    pub(crate) fn activate_toc_row(&self, index: usize) {
        let entry = self.toc.borrow().get(index).cloned();
        if let Some(entry) = entry {
            self.go_to_chapter(entry.chapter);
        }
    }

    pub(crate) fn bookmark_count(&self) -> usize {
        count_children(&self.bookmark_list)
    }

    pub(crate) fn activate_bookmark_add(&self) {
        self.add_bookmark();
    }

    pub(crate) fn activate_bookmark_jump(&self, index: usize) {
        self.jump_bookmark_at(index);
    }

    pub(crate) fn activate_bookmark_remove(&self, index: usize) {
        self.remove_bookmark_at(index);
    }

    /// 冒烟打开发书请求（app 桥 presign+download+解析；无桥=显式失败）。
    pub(crate) fn activate_open_book(&self, book_id: &str) {
        self.request(ReaderRequest::OpenBook {
            book_id: book_id.to_string(),
        });
    }

    /// 冒烟注入：媒体键动作（真钩子只进 Windows 输入链路且出声不可见于同步
    /// 断言；冒烟直渲分发语义——同 activate_* 定位）。
    pub(crate) fn inject_media_key(&self, action: crate::media_key::MediaKeyAction) {
        self.handle_media_key(action);
    }
}

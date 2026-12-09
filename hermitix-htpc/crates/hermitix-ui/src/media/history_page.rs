#![allow(unused_imports)]
//! 媒体观看历史页（`media.history`，⑮轮 · 原型 P14 · 05 §1.4 页面地图）。
//!
//! 职责：**全量记录 + 继续观看**（与首页 continue 同源）。
//!
//! 纪律：
//! - 数据源 = `history::fetch_history`（**limit 默认 50，禁按 page/size 解析**，D-MEDIA-04）；
//! - 「继续观看」**复用既有 `Play` 请求族**（禁另立请求族）+ 经导航共享槽跳播放器页；
//! - 位置/时长未知 → **不显示进度数字**（禁 0 冒充未知）。

use std::cell::RefCell;
use std::rc::Rc;

use async_channel::Sender;
use gtk4::prelude::*;
use gtk4::{Align, Button, Label, ListBox, Orientation};

use super::types::{HistoryRowData, MediaEvent, MediaPageContext, MediaRequest};

/// 观看历史页（`media.history`）。
#[derive(Clone)]
pub struct HistoryPage {
    /// 页根（入 media 域的域内栈）。
    pub(crate) page: gtk4::Box,
    /// 页头反馈行。
    pub(crate) hint: Label,
    /// 记录列表。
    pub(crate) rows_list: ListBox,
    /// 记录数标签。
    pub(crate) count_label: Label,
    /// 当前行数据（渲染用）。
    pub(crate) rows: Rc<RefCell<Vec<HistoryRowData>>>,
    /// 事件通道（app 侧回包）。
    pub(crate) events_sender: Sender<MediaEvent>,
    /// 共享请求通道（app 注入）。
    pub(crate) on_request: super::types::MediaRequestFn,
    /// 导航触发共享槽（⑪轮；壳层回填；槽空 → 不跳页，禁假跳转）。
    pub(crate) navigate_slot: super::types::NavigateSlot,
}

impl HistoryPage {
    /// 构建历史页（context 提供共享请求通道）。
    pub fn build(context: &MediaPageContext) -> Self {
        let (page, hint) =
            crate::pages::page_header("观看历史", "media.history · 全量记录 + 继续观看", &[]);
        let count_label = Label::new(Some("共 0 条"));
        count_label.set_halign(Align::Start);
        count_label.add_css_class("hermitix-caption");
        page.append(&count_label);
        let rows_list = ListBox::new();
        rows_list.set_selection_mode(gtk4::SelectionMode::None);
        page.append(&rows_list);

        let events_sender = context.events_sender.clone();
        let history = Self {
            page,
            hint,
            rows_list,
            count_label,
            rows: Rc::new(RefCell::new(Vec::new())),
            events_sender,
            on_request: context.on_request.clone(),
            navigate_slot: context.navigate_slot.clone(),
        };
        history.spawn_event_loop(context.events_receiver.clone());
        history
    }

    /// 派发请求（经 context 共享通道）。
    pub(crate) fn request(&self, request: MediaRequest) {
        let (sender, receiver) = async_channel::unbounded();
        (self.on_request)(request, sender);
        let target = self.events_sender.clone();
        gtk4::glib::spawn_future_local(async move {
            while let Ok(event) = receiver.recv().await {
                let _ = target.send_blocking(event);
            }
        });
    }

    /// 事件循环（app 回包 → 主线程渲染）。
    fn spawn_event_loop(&self, receiver: async_channel::Receiver<MediaEvent>) {
        let page = self.clone();
        gtk4::glib::spawn_future_local(async move {
            while let Ok(event) = receiver.recv().await {
                page.apply_event(event);
            }
        });
    }

    /// 渲染事件（页面只渲染，不做业务判断）。
    pub(crate) fn apply_event(&self, event: MediaEvent) {
        match event {
            MediaEvent::HistoryRows { rows } => self.render_rows(&rows),
            MediaEvent::Failed { request, message } => {
                self.hint.set_text(&format!("{request}失败：{message}"));
            }
            _ => {}
        }
    }

    /// 渲染记录列表（每行含「继续观看」）。
    fn render_rows(&self, rows: &[HistoryRowData]) {
        *self.rows.borrow_mut() = rows.to_vec();
        while let Some(child) = self.rows_list.first_child() {
            self.rows_list.remove(&child);
        }
        for row in rows {
            let cell = gtk4::Box::new(Orientation::Horizontal, 8);
            let text = Label::new(Some(&history_row_text(row)));
            text.set_halign(Align::Start);
            text.set_hexpand(true);
            text.add_css_class("hermitix-body");
            let play_button = Button::with_label("继续观看");
            play_button.add_css_class("hermitix-chip");
            let page_for_play = self.clone();
            let item_id = row.item_id.clone();
            play_button.connect_clicked(move |_| {
                // 复用既有 `Play` 请求族（禁另立）+ 跳播放器页（经导航共享槽）。
                page_for_play.request(MediaRequest::Play {
                    media_id: item_id.clone(),
                });
                let navigate = page_for_play.navigate_slot.borrow().clone();
                if let Some(navigate) = navigate {
                    navigate("media.player");
                }
            });
            cell.append(&text);
            cell.append(&play_button);
            let list_row = gtk4::ListBoxRow::new();
            list_row.set_selectable(false);
            list_row.set_child(Some(&cell));
            self.rows_list.append(&list_row);
        }
        self.count_label
            .set_text(&format!("共 {} 条记录", rows.len()));
    }
}

/// 历史行文案（纯函数，可单测）：`标题 · 01:05 / 02:36 · 最后播放时间`。
///
/// 位置/时长未知 → **不显示进度段**（禁 0 冒充未知）；时间未知 → 不显示时间段。
pub fn history_row_text(row: &HistoryRowData) -> String {
    let mut parts: Vec<String> = Vec::new();
    parts.push(row.item_id.clone());
    if let (Some(position), Some(duration)) = (row.position_secs, row.duration_secs) {
        // 时钟形态（保留秒；⑮轮：与简介用的 `2h36m` 形态分属两判据）。
        if let Some(text) = hermitix_core::router::media_clock_text(Some(duration)) {
            let position_text = hermitix_core::router::media_clock_text(Some(position))
                .unwrap_or_else(|| "?".to_string());
            parts.push(format!("{position_text} / {text}"));
        }
    }
    if let Some(time) = row
        .last_played_at
        .as_deref()
        .filter(|s| !s.trim().is_empty())
    {
        parts.push(time.to_string());
    }
    parts.join(" · ")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// ⑮轮：历史行文案（正例 + 反例：位置/时长未知 → 不显示进度段，禁 0 冒充）。
    #[test]
    fn history_row_text_skips_unknown_progress() {
        let full = HistoryRowData {
            item_id: "m1".to_string(),
            position_secs: Some(65),
            duration_secs: Some(156),
            last_played_at: Some("2026-09-01T10:00:00Z".to_string()),
        };
        let text = history_row_text(&full);
        assert!(text.contains("m1"), "{}", text);
        assert!(text.contains("01:05 / 02:36"), "{}", text);
        assert!(text.contains("2026-09-01"), "{}", text);
        // 反例：位置/时长未知 → 不出现进度段（禁 0m0s 冒充）。
        let unknown = HistoryRowData {
            item_id: "m2".to_string(),
            position_secs: None,
            duration_secs: None,
            last_played_at: None,
        };
        assert_eq!(history_row_text(&unknown), "m2", "未知项不得拼进文案");
    }
}

// media submodule rule-22 split 2026-12-08
#[allow(unused_imports)]
use std::cell::{Cell, RefCell};
#[allow(unused_imports)]
use std::collections::HashSet;
#[allow(unused_imports)]
use std::rc::Rc;

#[allow(unused_imports)]
use async_channel::Sender;
#[allow(unused_imports)]
use gtk4::prelude::*;
#[allow(unused_imports)]
use gtk4::{
    Align, Box as GtkBox, Button, CheckButton, DropDown, Entry, Expression, Label, ListBox,
    Orientation, StringList,
};

#[allow(unused_imports)]
use super::types::*;
#[allow(unused_imports)]
use super::widgets::*;
#[allow(unused_imports)]
use crate::pages::{page_header, section};

impl MediaPage {
    pub(crate) fn render_tree(&self) {
        clear_list(&self.tree);
        let all = gtk4::ListBoxRow::new();
        all.set_widget_name("all");
        let all_box = GtkBox::new(Orientation::Horizontal, 8);
        all_box.set_margin_start(8);
        all_box.set_margin_end(8);
        all_box.set_margin_top(4);
        all_box.set_margin_bottom(4);
        let all_name = GtkBox::new(Orientation::Horizontal, 6);
        let all_label = Label::new(Some("全部"));
        all_label.set_halign(Align::Start);
        all_name.append(&all_label);
        let all_count = Label::new(Some(&self.item_rows.borrow().len().to_string()));
        all_count.set_halign(Align::Start);
        all_count.add_css_class("hermitix-caption");
        all_box.append(&all_name);
        all_box.append(&all_count);
        all.set_child(Some(&all_box));
        all.set_selectable(false);
        wire_row_filter(&all_box, self, None);
        self.tree.append(&all);

        let filter = self.current_filter.borrow().clone();
        let categories = self.categories.borrow().clone();
        for category in &categories {
            let row = self.tree_category_row(category, filter.as_deref());
            self.tree.append(&row);
        }
    }

    pub(crate) fn tree_category_row(
        &self,
        category: &CategoryRow,
        active: Option<&str>,
    ) -> gtk4::ListBoxRow {
        let row = gtk4::ListBoxRow::new();
        row.set_widget_name(&category.id);
        row.add_css_class("hermitix-tree-row");
        if active == Some(category.id.as_str()) {
            row.add_css_class("active");
        }
        let cell = GtkBox::new(Orientation::Horizontal, 8);
        cell.set_margin_start(8);
        cell.set_margin_end(8);
        cell.set_margin_top(4);
        cell.set_margin_bottom(4);

        let name_area = GtkBox::new(Orientation::Horizontal, 6);
        name_area.set_hexpand(true);
        name_area.set_margin_start(16 * category.depth as i32);
        let name = Label::new(Some(&category.name));
        name.set_halign(Align::Start);
        name_area.append(&name);
        cell.append(&name_area);

        let count = Label::new(Some(&category.item_count.unwrap_or(0).to_string()));
        count.set_halign(Align::Start);
        count.add_css_class("hermitix-caption");
        cell.append(&count);

        let child_button = Button::with_label("子级");
        child_button.add_css_class("hermitix-chip");
        let page_for_child = self.clone();
        let id_for_child = category.id.clone();
        child_button.connect_clicked(move |_| {
            page_for_child.open_new_row(Some(id_for_child.clone()));
        });
        cell.append(&child_button);

        let rename_button = Button::with_label("重命名");
        rename_button.add_css_class("hermitix-chip");
        let page_for_rename = self.clone();
        let id_for_rename = category.id.clone();
        rename_button.connect_clicked(move |_| {
            page_for_rename.open_rename_row(&id_for_rename);
        });
        cell.append(&rename_button);

        let delete_button = Button::with_label("删除");
        delete_button.add_css_class("hermitix-chip");
        let page_for_delete = self.clone();
        let id_for_delete = category.id.clone();
        delete_button.connect_clicked(move |button| {
            page_for_delete.tree_delete_clicked(&id_for_delete, button);
        });
        cell.append(&delete_button);

        row.set_child(Some(&cell));
        row.set_selectable(false);
        wire_row_filter(&name_area, self, Some(category.id.clone()));
        row
    }

    pub(crate) fn render_items(&self) {
        clear_list(&self.items_list);
        let items = self.item_rows.borrow().clone();
        self.suppress_toggle.set(true);
        for item in &items {
            let mut title = item.title.clone();
            if item.watched {
                title.push_str("（已看）");
            }
            if let Some(name) = &item.category_name {
                title.push_str(&format!(" · {name}"));
            }
            let check = CheckButton::with_label(&title);
            check.set_active(self.selected_ids.borrow().contains(&item.id));
            let page_for_toggle = self.clone();
            let id_for_toggle = item.id.clone();
            check.connect_toggled(move |button| {
                page_for_toggle.card_toggled(&id_for_toggle, button.is_active());
            });
            // 播放入口 chip（原型 P7「播放」逐字文案；M7-播放入口批①）：
            // 作用于当前选集（恰选 1 条；守卫在 resolve_play_target 纯函数）。
            let play_button = Button::with_label("播放");
            play_button.add_css_class("hermitix-chip");
            let page_for_play = self.clone();
            let id_for_play = item.id.clone();
            play_button.connect_clicked(move |_| {
                page_for_play.play_item(&id_for_play);
            });
            // 详情入口 chip（⑭轮：媒体库 → 详情是原型 P7 的既定流；
            // 入口形态沿用③轮行级 chip 范式，禁另起一套）。
            // 动作：发 `LoadDetail`（回包经**共享事件通道**广播 → 详情页渲染）
            // + 导航到域内路由页 `media.detail`（经⑪轮导航共享槽）。
            let detail_button = Button::with_label("详情");
            detail_button.add_css_class("hermitix-chip");
            let page_for_detail = self.clone();
            let id_for_detail = item.id.clone();
            detail_button.connect_clicked(move |_| {
                page_for_detail.load_detail(&id_for_detail);
            });
            // ⑮轮：域内页入口 chip（转码任务 / 观看历史）——点击=发加载请求 + 切页。
            // 入口形态沿用行级 chip 范式（禁另起一套）。
            let transcode_button = Button::with_label("转码");
            transcode_button.add_css_class("hermitix-chip");
            let page_for_transcode = self.clone();
            transcode_button.connect_clicked(move |_| {
                page_for_transcode
                    .open_domain_page(MediaRequest::LoadTranscodeTasks, "media.transcode");
            });
            let history_button = Button::with_label("历史");
            history_button.add_css_class("hermitix-chip");
            let page_for_history = self.clone();
            history_button.connect_clicked(move |_| {
                page_for_history.open_domain_page(MediaRequest::LoadHistory, "media.history");
            });
            // ⑰轮：下载**队列**入口 chip → 发 `LoadDownloads` + 切 `media.downloads`。
            // ⑲轮：文案由「下载」改为「**队列**」——与本轮新增的「下载」（发起下载）区分
            // （Q-P32：两枚 chip 同名易混 → 语义分名）。
            let downloads_button = Button::with_label("队列");
            downloads_button.add_css_class("hermitix-chip");
            let page_for_downloads = self.clone();
            downloads_button.connect_clicked(move |_| {
                page_for_downloads.open_domain_page(MediaRequest::LoadDownloads, "media.downloads");
            });
            // ⑲轮：**发起下载**入口 chip → 发 `StartDownload`（presign → 提交任务；标题随带）。
            let start_download_button = Button::with_label("下载");
            start_download_button.add_css_class("hermitix-chip");
            let page_for_start = self.clone();
            let id_for_start = item.id.clone();
            start_download_button.connect_clicked(move |_| {
                page_for_start.request(MediaRequest::StartDownload {
                    media_id: id_for_start.clone(),
                });
            });
            let cell = GtkBox::new(Orientation::Horizontal, 8);
            cell.set_margin_start(8);
            cell.set_margin_end(8);
            cell.set_margin_top(2);
            cell.set_margin_bottom(2);
            cell.append(&check);
            cell.append(&play_button);
            cell.append(&detail_button);
            cell.append(&transcode_button);
            cell.append(&history_button);
            cell.append(&downloads_button);
            cell.append(&start_download_button);
            let row = gtk4::ListBoxRow::new();
            row.set_selectable(false);
            row.set_child(Some(&cell));
            self.items_list.append(&row);
        }
        self.suppress_toggle.set(false);
        let total = items.len();
        self.item_count_label
            .set_text(&format!("共 {total} 项（勾选后经批量条归类）"));
        self.update_selected_label();
    }

    pub(crate) fn rebuild_targets(&self) {
        let categories = self.categories.borrow().clone();
        let names: Vec<&str> = categories.iter().map(|c| c.name.as_str()).collect();
        // StringList 不可变体：整体换模型（索引与 ids 同序重建）。
        let model = StringList::new(&names);
        self.target_dropdown.set_model(Some(&model));
        *self.target_ids.borrow_mut() = categories.iter().map(|c| c.id.clone()).collect();
        self.target_dropdown.set_sensitive(!categories.is_empty());
        if !categories.is_empty() {
            self.target_dropdown.set_selected(0);
        }
    }

    /// 统计卡渲染（C-2：history 聚合行；空态显式文案，禁假数据行）。
    pub(crate) fn render_stats(&self) {
        clear_list(&self.stats_list);
        let rows = self.stat_rows.borrow().clone();
        for stat in &rows {
            let label = Label::new(Some(&format_stat_line(stat)));
            label.set_halign(Align::Start);
            label.add_css_class("hermitix-body");
            let row = gtk4::ListBoxRow::new();
            row.set_selectable(false);
            row.set_child(Some(&label));
            self.stats_list.append(&row);
        }
        let count_line = if rows.is_empty() {
            "暂无播放记录（刷新后按最近记录聚合）".to_string()
        } else {
            format!("共 {} 行（按播放次数排序；数据窗由服务端限制）", rows.len())
        };
        self.stats_count_label.set_text(&count_line);
    }
}

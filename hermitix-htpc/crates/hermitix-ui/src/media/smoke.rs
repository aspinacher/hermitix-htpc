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

#[allow(dead_code)]
impl MediaPage {
    /// 冒烟注入：模拟一次 Loaded（绕过桥，直接渲染）。
    pub(crate) fn inject_loaded(
        &self,
        categories: Vec<CategoryRow>,
        items: Vec<MediaCardItem>,
        stats: Vec<StatRow>,
    ) {
        self.apply_event(MediaEvent::Loaded {
            categories,
            items,
            stats,
        });
    }

    pub(crate) fn feedback_text(&self) -> String {
        self.hint.text().to_string()
    }

    pub(crate) fn tree_row_count(&self) -> usize {
        count_children(&self.tree)
    }

    pub(crate) fn card_count(&self) -> usize {
        count_children(&self.items_list)
    }

    pub(crate) fn new_row_visible(&self) -> bool {
        self.new_row.is_visible()
    }

    pub(crate) fn selected_text(&self) -> String {
        self.selected_label.text().to_string()
    }

    pub(crate) fn set_new_name(&self, name: &str) {
        self.new_entry.set_text(name);
    }

    pub(crate) fn set_keyword(&self, keyword: &str) {
        self.search_entry.set_text(keyword);
    }

    pub(crate) fn activate_refresh(&self) {
        self.refresh_button.emit_clicked();
    }

    pub(crate) fn activate_new_root(&self) {
        // 2026-12-04 改版：常驻按钮已除名，冒烟经同语义行内流程走右键菜单路径
        // （open_new_row(None) 与菜单项/旧按钮共用唯一收口）。
        self.open_new_row(None);
    }

    /// 右键菜单「取消」收口（2026-12-04 改版）：与 new_cancel 按钮同一
    /// 实现——行收起 + 挂起态复位（界面复归打开前状态，冒烟经此断言）。
    pub(crate) fn cancel_new_row(&self) {
        self.close_inline_rows();
    }

    pub(crate) fn activate_new_confirm(&self) {
        self.new_confirm_button.emit_clicked();
    }

    pub(crate) fn activate_search(&self) {
        self.search_button.emit_clicked();
    }

    pub(crate) fn activate_select_all(&self) {
        self.select_all_button.emit_clicked();
    }

    pub(crate) fn activate_assign(&self) {
        self.assign_button.emit_clicked();
    }

    pub(crate) fn activate_delete(&self) {
        self.delete_button.emit_clicked();
    }

    /// 批量删除按钮当前文案（两步确认态取证：「批量删除」/「确认？」）。
    pub(crate) fn delete_button_label(&self) -> String {
        self.delete_button
            .label()
            .map(|label| label.to_string())
            .unwrap_or_default()
    }

    pub(crate) fn stat_count(&self) -> usize {
        count_children(&self.stats_list)
    }

    pub(crate) fn stats_count_text(&self) -> String {
        self.stats_count_label.text().to_string()
    }

    /// 冒烟勾选：翻转第 index 张卡的勾选态（set_active 回压 toggled，与用户点击同路）。
    pub(crate) fn toggle_card(&self, index: usize) {
        let Some(row) = nth_child(&self.items_list, index) else {
            return;
        };
        let Some(check) = row.child().and_then(|c| c.downcast::<CheckButton>().ok()) else {
            return;
        };
        check.set_active(!check.is_active());
    }
}

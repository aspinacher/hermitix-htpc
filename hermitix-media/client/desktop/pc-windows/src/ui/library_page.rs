//! 媒体库列表页（GTK4）：展示服务端媒体列表并返回选中项。

use gtk4::prelude::*;
use gtk4::{Label, ListBox, ListBoxRow, ScrolledWindow};

#[derive(Clone)]
pub struct LibraryPage {
    list: ListBox,
    scroll: ScrolledWindow,
}

impl Default for LibraryPage {
    fn default() -> Self {
        Self::new()
    }
}

impl LibraryPage {
    pub fn new() -> Self {
        let list = ListBox::new();
        list.set_selection_mode(gtk4::SelectionMode::Single);
        list.set_activate_on_single_click(true);

        let scroll = ScrolledWindow::builder()
            .vexpand(true)
            .hexpand(true)
            .child(&list)
            .build();

        Self { list, scroll }
    }

    /// 供界面挂载的根控件
    pub fn widget(&self) -> &ScrolledWindow {
        &self.scroll
    }

    pub fn list(&self) -> &ListBox {
        &self.list
    }

    /// 用新的标题列表替换全部行
    pub fn set_items(&self, titles: &[String]) {
        while let Some(child) = self.list.first_child() {
            self.list.remove(&child);
        }
        for (i, title) in titles.iter().enumerate() {
            let row = ListBoxRow::new();
            let label = Label::new(Some(&format!("{}. {}", i + 1, title)));
            label.set_xalign(0.0);
            label.set_ellipsize(gtk4::pango::EllipsizeMode::End);
            label.set_margin_top(6);
            label.set_margin_bottom(6);
            label.set_margin_start(8);
            label.set_margin_end(8);
            row.set_child(Some(&label));
            self.list.append(&row);
        }
    }

    /// 空列表时显示的占位文本
    pub fn set_placeholder(&self, text: &str) {
        let row = ListBoxRow::new();
        row.set_activatable(false);
        row.set_selectable(false);
        let label = Label::new(Some(text));
        label.set_xalign(0.0);
        label.set_margin_top(8);
        label.set_margin_bottom(8);
        label.set_margin_start(8);
        label.set_margin_end(8);
        row.set_child(Some(&label));
        self.list.append(&row);
    }

#[allow(dead_code)]  // 预留
    /// 当前选中行索引（无选中返回 None）
    pub fn selected_index(&self) -> Option<usize> {
        let row = self.list.selected_row()?;
        let idx = row.index();
        if idx < 0 {
            None
        } else {
            Some(idx as usize)
        }
    }

#[allow(dead_code)]  // 预留
    /// 从列表里移除一行（供播放页等复用）
    pub fn remove_row(&self, index: i32) {
        if let Some(row) = self.list.row_at_index(index) {
            self.list.remove(&row);
        }
    }
}

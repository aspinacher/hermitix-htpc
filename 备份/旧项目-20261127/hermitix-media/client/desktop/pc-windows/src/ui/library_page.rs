//! 媒体库列表页（GTK4）：展示服务端媒体列表并返回选中项。

use gtk4::prelude::*;
use gtk4::{Label, ListBox, ListBoxRow, ScrolledWindow};

#[derive(Clone)]
pub struct LibraryPage {
    list: ListBox,
    scroll: ScrolledWindow,
    // 当前渲染的条目子集（行序与之一一对应；搜索过滤后与全量列表不同序）
    shown: std::cell::RefCell<Vec<crate::library::MediaItem>>,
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
        // 平台惯例：单击选中、双击/回车激活（激活 → 播放，gui 侧接线）
        list.set_activate_on_single_click(false);

        let scroll = ScrolledWindow::builder()
            .vexpand(true)
            .hexpand(true)
            .child(&list)
            .build();

        Self { list, scroll, shown: std::cell::RefCell::new(Vec::new()) }
    }

    /// 供界面挂载的根控件
    pub fn widget(&self) -> &ScrolledWindow {
        &self.scroll
    }

    pub fn list(&self) -> &ListBox {
        &self.list
    }

    /// 用新的标题列表替换全部行
    /// 用新的条目列表替换全部行（封面占位尺寸严格恒定 160x90 + 元数据行）
    pub fn set_items(&self, items: &[crate::library::MediaItem]) {
        *self.shown.borrow_mut() = items.to_vec();
        while let Some(child) = self.list.first_child() {
            self.list.remove(&child);
        }
        for (i, item) in items.iter().enumerate() {
            let row = ListBoxRow::new();
            let h = gtk4::Box::new(gtk4::Orientation::Horizontal, 10);
            h.set_margin_top(6);
            h.set_margin_bottom(6);
            h.set_margin_start(8);
            h.set_margin_end(8);
            // 封面占位：尺寸严格恒定（无封面时显示占位图标）
            let cover = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
            cover.set_size_request(160, 90);
            cover.set_valign(gtk4::Align::Center);
            cover.add_css_class("cover-placeholder");
            let icon = Label::new(Some("🎬"));
            icon.add_css_class("cover-icon");
            icon.set_halign(gtk4::Align::Center);
            icon.set_valign(gtk4::Align::Center);
            // GTK4 Box 子项默认按自然高度靠顶排：vexpand 拿满剩余高度后 valign Center 才能垂直居中
            icon.set_vexpand(true);
            cover.append(&icon);
            h.append(&cover);
            // 标题 + 元数据（时长/大小）
            let v = gtk4::Box::new(gtk4::Orientation::Vertical, 4);
            v.set_valign(gtk4::Align::Center);
            v.set_hexpand(true);
            let label = Label::new(Some(&format!("{}. {}", i + 1, item.title())));
            label.set_xalign(0.0);
            label.set_ellipsize(gtk4::pango::EllipsizeMode::End);
            label.add_css_class("item-title");
            v.append(&label);
            let mut parts: Vec<String> = Vec::new();
            if let Some(d) = item.duration {
                if d > 0 {
                    parts.push(format!("{}:{:02}", d / 60, d % 60));
                }
            }
            if let Some(sz) = item.file_size {
                if sz > 0 {
                    if let Some(s) = format_size(sz) {
                        parts.push(s);
                    }
                }
            }
            if !parts.is_empty() {
                let meta = Label::new(Some(&parts.join(" · ")));
                meta.set_xalign(0.0);
                meta.add_css_class("item-meta");
                v.append(&meta);
            }
            h.append(&v);
            row.set_child(Some(&h));
            // 悬停显示对象键：标题被重命名后仍可凭原始文件名识别条目
            if let Some(ok) = &item.object_key {
                row.set_tooltip_text(Some(ok));
            }
            self.list.append(&row);
        }
    }

    /// 当前行序号对应的媒体（行=当前渲染子集，搜索过滤后与全量列表不同序）
    pub fn media_at(&self, idx: usize) -> Option<crate::library::MediaItem> {
        self.shown.borrow().get(idx).cloned()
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

/// 字节数转可读大小：B/KB/MB/GB 自动换档（测试库里有几十字节的占位文件，直接按 MB 舍入会显示成 0 MB）
fn format_size(sz: i64) -> Option<String> {
    if sz <= 0 {
        return None;
    }
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let b = sz as f64;
    if b < KB {
        Some(format!("{} B", sz))
    } else if b < MB {
        Some(format!("{:.0} KB", b / KB))
    } else if b < GB {
        Some(format!("{:.1} MB", b / MB))
    } else {
        Some(format!("{:.2} GB", b / GB))
    }
}

#[cfg(test)]
mod tests {
    use super::format_size;

    #[test]
    fn size_formats_all_tiers() {
        assert_eq!(format_size(29).as_deref(), Some("29 B"));
        assert_eq!(format_size(512).as_deref(), Some("512 B"));
        assert_eq!(format_size(1024).as_deref(), Some("1 KB"));
        assert_eq!(format_size(52_428_800).as_deref(), Some("50.0 MB"));
        assert_eq!(format_size(2_147_483_648).as_deref(), Some("2.00 GB"));
        assert_eq!(format_size(0), None);
        assert_eq!(format_size(-5), None);
    }
}

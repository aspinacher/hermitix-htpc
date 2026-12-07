//! 图片域 GTK 零件助手（2026-12-07 规则 22 从 vision/page.rs 拆出）：
//! listbox/flowbox 清点与计数、Picture 落盘图显示、分页默认常量。

use gtk4::prelude::*;

/// 单页 limit 默认（契约默认 60；与域 timeline::DEFAULT_LIMIT 同值不同源——
/// UI 只做短批终止判据，值单一事实源在域侧）。
pub const DEFAULT_PAGE_LIMIT: usize = 60;

/// ListBox 清空（边遍历边摘除）。
pub(crate) fn clear_listbox(list: &gtk4::ListBox) {
    let mut child = list.first_child();
    while let Some(widget) = child {
        let next = widget.next_sibling();
        list.remove(&widget);
        child = next;
    }
}

/// ListBox 子件计数。
pub(crate) fn count_listbox_children(list: &gtk4::ListBox) -> usize {
    let mut count = 0usize;
    let mut child = list.first_child();
    while let Some(widget) = child {
        count += 1;
        child = widget.next_sibling();
    }
    count
}

/// FlowBox 子件清空（边遍历边摘除；无 remove_all）。
pub(crate) fn clear_flowbox(grid: &gtk4::FlowBox) {
    let mut child = grid.first_child();
    while let Some(widget) = child {
        let next = widget.next_sibling();
        grid.remove(&widget);
        child = next;
    }
}

/// FlowBox 子件计数。
pub(crate) fn count_flowbox_children(grid: &gtk4::FlowBox) -> usize {
    let mut count = 0usize;
    let mut child = grid.first_child();
    while let Some(widget) = child {
        count += 1;
        child = widget.next_sibling();
    }
    count
}

/// 文件 → Picture（gdk 内容嗅探解码；失败=false 由调用方显式反馈）。
pub(crate) fn set_picture_from_file(picture: &gtk4::Picture, path: &str) -> bool {
    match gtk4::gdk::Texture::from_filename(path) {
        Ok(texture) => {
            picture.set_paintable(Some(&texture));
            true
        }
        Err(error) => {
            eprintln!("[vision] 图片解码失败 {path}: {error}");
            false
        }
    }
}

// media widgets rule-22 split
#[allow(unused_imports)]
use super::types::*;
#[allow(unused_imports)]
use gtk4::prelude::*;
#[allow(unused_imports)]
use gtk4::Box as GtkBox;
#[allow(unused_imports)]
use gtk4::ListBox;

/// 清空列表容器全部子件（ListBox 无 remove_all；边遍历边摘除）。
pub(crate) fn clear_list(list: &ListBox) {
    let mut child = list.first_child();
    while let Some(widget) = child {
        let next = widget.next_sibling();
        list.remove(&widget);
        child = next;
    }
}

pub(crate) fn count_children(list: &ListBox) -> usize {
    let mut count = 0;
    let mut child = list.first_child();
    while let Some(widget) = child {
        count += 1;
        child = widget.next_sibling();
    }
    count
}

/// 树行/「全部」行点击区接线：手势只挂名区（按钮是兄弟节点，点击不穿透手势）。
pub(crate) fn wire_row_filter(name_area: &GtkBox, page: &MediaPage, category_id: Option<String>) {
    let gesture = gtk4::GestureClick::new();
    let page_for_click = page.clone();
    gesture.connect_pressed(move |_, _, _, _| {
        page_for_click.filter_by(category_id.clone());
    });
    name_area.add_controller(gesture);
}

pub(crate) fn nth_child(list: &ListBox, index: usize) -> Option<gtk4::ListBoxRow> {
    let mut child = list.first_child();
    let mut seen = 0;
    while let Some(widget) = child {
        if seen == index {
            return widget.downcast::<gtk4::ListBoxRow>().ok();
        }
        seen += 1;
        child = widget.next_sibling();
    }
    None
}

//! 导航收口 helper（rule-22 拆分：自 shell.rs 迁入）。

use gtk4::prelude::*;
use gtk4::{Button, Stack};

/// 单一导航收口：切页 + active 态联动（导航按钮与快捷入口共用）。
pub(super) fn select_view(stack: &Stack, buttons: &[(String, Button)], id: &str) {
    stack.set_visible_child_name(id);
    for (other_id, other_btn) in buttons {
        if other_id == id {
            other_btn.add_css_class("active");
        } else {
            other_btn.remove_css_class("active");
        }
    }
}

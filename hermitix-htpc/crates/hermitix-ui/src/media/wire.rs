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
use crate::media::widgets::{clear_list, count_children};
#[allow(unused_imports)]
use crate::pages::{page_header, section};

impl MediaPage {
    /// 信号接线（build 之后 Self 完整，闭包一律克隆页句柄）。
    pub(crate) fn wire(
        &self,
        new_cancel: &Button,
        rename_confirm: &Button,
        rename_cancel: &Button,
    ) {
        self.hint
            .set_text("点击「刷新」加载分类与条目；未登录或未配置服务端时将显式失败。");

        let for_refresh = self.clone();
        self.refresh_button.connect_clicked(move |_| {
            for_refresh.request(MediaRequest::Refresh);
        });
        // 检索提交（Enter 或按钮）：与 HeaderBar 全局检索同一 Enter 提交口径。
        let for_search = self.clone();
        let entry_for_search = self.search_entry.clone();
        let do_search = move || {
            let keyword = entry_for_search.text().to_string();
            for_search.request(MediaRequest::Search { keyword });
        };
        let do_search_click = do_search.clone();
        self.search_button
            .connect_clicked(move |_| do_search_click());
        self.search_entry.connect_activate(move |_| do_search());
        let for_select_all = self.clone();
        self.select_all_button.connect_clicked(move |_| {
            for_select_all.toggle_select_all();
        });
        let for_assign = self.clone();
        self.assign_button.connect_clicked(move |_| {
            for_assign.submit_assign();
        });
        let for_delete = self.clone();
        self.delete_button.connect_clicked(move |_| {
            for_delete.submit_delete();
        });
        // 停止播放（M7-播放入口批①）：清会话请求（无会话时由 app 侧显式失败）。
        let for_stop = self.clone();
        self.stop_playback_button.connect_clicked(move |_| {
            for_stop.request(MediaRequest::StopPlayback);
        });
        let for_new_confirm = self.clone();
        self.new_confirm_button.connect_clicked(move |_| {
            for_new_confirm.submit_new();
        });
        let for_new_cancel = self.clone();
        new_cancel.connect_clicked(move |_| for_new_cancel.close_inline_rows());
        let for_rename_confirm = self.clone();
        rename_confirm.connect_clicked(move |_| for_rename_confirm.submit_rename());
        let for_rename_cancel = self.clone();
        rename_cancel.connect_clicked(move |_| for_rename_cancel.close_inline_rows());
    }

    pub(crate) fn request(&self, request: MediaRequest) {
        (self.context.on_request)(request, self.events_sender.clone());
    }
}

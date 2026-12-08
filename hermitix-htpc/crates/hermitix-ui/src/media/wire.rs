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
        // —— ③步 播放控制条接线 ——
        // 倍速：点击=请求「推进到下一档」（档位集合唯一真相在域层 speed_levels；
        // UI **不持档位表**——hermitix-ui 零依赖域 crate 纪律，故只发意图不带值）。
        let for_speed = self.clone();
        self.speed_button.connect_clicked(move |_| {
            for_speed.request(MediaRequest::NextSpeed);
        });
        // 音轨：点击=推进到下一轨（真实轨列表需 mpv property 探测，属后续批；
        // 本步只给「下一轨」简式，索引合法性由域层 validate_track_index 判）。
        let for_track = self.clone();
        self.audio_track_button.connect_clicked(move |_| {
            let next = for_track.audio_track_index.get() + 1;
            for_track.audio_track_index.set(next);
            for_track.request(MediaRequest::SetAudioTrack { aid: next });
        });
        // 跳过片头：有标记=seek 到 intro；无标记=app 侧显式失败（禁假跳过）。
        let for_skip = self.clone();
        self.skip_intro_button.connect_clicked(move |_| {
            for_skip.request(MediaRequest::SkipIntro);
        });
        // 暂停/继续（⑤步）：两个独立请求（禁 UI 侧 toggle 猜态——app 层按会话真实态判定）。
        let for_pause = self.clone();
        self.pause_button.connect_clicked(move |_| {
            for_pause.request(MediaRequest::PausePlayback);
        });
        let for_resume = self.clone();
        self.resume_button.connect_clicked(move |_| {
            for_resume.request(MediaRequest::ResumePlayback);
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

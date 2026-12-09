#![allow(unused_imports)]
//! 媒体转码任务页（`media.transcode`，⑮轮 · 原型 P13 · 05 §1.4 页面地图）。
//!
//! 职责：**任务队列 + 档位只读 + 提交转码**。
//!
//! 纪律（口径来自原型 P13:1811-1812 自注）：
//! - **档位只读**：档位由服务端策略下发，客户端**不接受本地修改** → 不提供 CRUD UI；
//! - **「取消任务」按钮不渲染**：服务端**无 cancel 端点**（原型自注）→ 无端点=假功能（Q-P24）；
//! - 进度轮询 **3s**（WS 无推送→降级 3s，04 §5.3）；
//! - 进度未知 → **不显示百分比**（禁 0 冒充未知）。

use std::cell::RefCell;
use std::rc::Rc;

use async_channel::Sender;
use gtk4::prelude::*;
use gtk4::{Align, Button, Entry, Label, ListBox, Orientation, ProgressBar};

use super::types::{
    MediaEvent, MediaPageContext, MediaRequest, TranscodeProfileData, TranscodeTaskData,
};

/// 转码任务页（`media.transcode`）。
#[derive(Clone)]
pub struct TranscodePage {
    /// 页根（入 media 域的域内栈）。
    pub(crate) page: gtk4::Box,
    /// 页头反馈行。
    pub(crate) hint: Label,
    /// 任务列表。
    pub(crate) tasks_list: ListBox,
    /// 任务数标签。
    pub(crate) count_label: Label,
    /// 档位只读列表。
    pub(crate) profiles_list: ListBox,
    /// 提交表单：条目 id 输入。
    pub(crate) item_entry: Entry,
    /// 提交表单：档位下拉（**只读**档位中选一个提交）。
    pub(crate) profile_button: Button,
    /// 提交按钮（字段持有，禁绕路遍历控件树找按钮）。
    pub(crate) submit_button: Button,
    /// 当前选中的档位 id（None=未选）。
    pub(crate) selected_profile: Rc<RefCell<Option<String>>>,
    /// 任务数据（渲染用）。
    pub(crate) tasks: Rc<RefCell<Vec<TranscodeTaskData>>>,
    /// 事件通道（app 侧回包）。
    pub(crate) events_sender: Sender<MediaEvent>,
    /// 共享请求通道（app 注入）。
    pub(crate) on_request: super::types::MediaRequestFn,
}

impl TranscodePage {
    /// 构建转码页（context 提供共享请求通道）。
    pub fn build(context: &MediaPageContext) -> Self {
        let (page, hint) = crate::pages::page_header(
            "转码任务",
            "media.transcode · 任务队列 / 档位只读 / 提交转码",
            &[],
        );

        // —— 任务队列 ——
        let count_label = Label::new(Some("共 0 个任务"));
        count_label.set_halign(Align::Start);
        count_label.add_css_class("hermitix-caption");
        page.append(&count_label);
        let tasks_list = ListBox::new();
        tasks_list.set_selection_mode(gtk4::SelectionMode::None);
        page.append(&tasks_list);

        // —— 提交表单（条目 id + 档位）——
        let item_entry = Entry::new();
        item_entry.set_placeholder_text(Some("源条目 id"));
        let profile_button = Button::with_label("选择档位");
        profile_button.add_css_class("hermitix-btn-ghost");
        let submit_button = Button::with_label("提交转码");
        submit_button.add_css_class("hermitix-btn-ghost");
        let form_row = gtk4::Box::new(Orientation::Horizontal, 8);
        form_row.append(&item_entry);
        form_row.append(&profile_button);
        form_row.append(&submit_button);
        page.append(&form_row);

        // —— 档位只读列表 ——
        let profiles_list = ListBox::new();
        profiles_list.set_selection_mode(gtk4::SelectionMode::None);
        page.append(&profiles_list);

        let events_sender = context.events_sender.clone();
        let transcode = Self {
            page,
            hint,
            tasks_list,
            count_label,
            profiles_list,
            item_entry,
            profile_button,
            submit_button,
            selected_profile: Rc::new(RefCell::new(None)),
            tasks: Rc::new(RefCell::new(Vec::new())),
            events_sender,
            on_request: context.on_request.clone(),
        };
        transcode.wire_submit();
        transcode.spawn_event_loop(context.events_receiver.clone());
        transcode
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

    /// 接线：提交按钮 → `SubmitTranscode`（条目 id + 选中档位）。
    fn wire_submit(&self) {
        let for_submit = self.clone();
        self.submit_button.connect_clicked(move |_| {
            // Entry 取值走 `EntryExt::text()`（trait 方法；`Entry::text` 是构建器同名）。
            let item_id = for_submit.item_entry.text().to_string().trim().to_string();
            if item_id.is_empty() {
                for_submit.hint.set_text("请填写源条目 id");
                return;
            }
            let profile = for_submit.selected_profile.borrow().clone();
            let Some(profile_id) = profile else {
                for_submit.hint.set_text("请先选择档位");
                return;
            };
            for_submit.request(MediaRequest::SubmitTranscode {
                item_id,
                profile_id,
            });
        });
    }

    /// 渲染事件（页面只渲染，不做业务判断）。
    pub(crate) fn apply_event(&self, event: MediaEvent) {
        match event {
            MediaEvent::TranscodeTasks { tasks } => self.render_tasks(&tasks),
            MediaEvent::TranscodeProfiles { profiles } => self.render_profiles(&profiles),
            MediaEvent::Failed { request, message } => {
                self.hint.set_text(&format!("{request}失败：{message}"));
            }
            _ => {}
        }
    }

    /// 渲染任务列表（⑯轮 · Q-P24：**非终态**行带「取消」按钮——服务端已有 cancel 端点）。
    fn render_tasks(&self, tasks: &[TranscodeTaskData]) {
        *self.tasks.borrow_mut() = tasks.to_vec();
        while let Some(child) = self.tasks_list.first_child() {
            self.tasks_list.remove(&child);
        }
        for task in tasks {
            let cell = gtk4::Box::new(Orientation::Horizontal, 8);
            let text = Label::new(Some(&transcode_task_text(task)));
            text.set_halign(Align::Start);
            text.set_hexpand(true);
            text.add_css_class("hermitix-body");
            // 进度条：进度未知 → 不渲染百分比（禁 0 冒充）。
            let bar = ProgressBar::new();
            bar.set_show_text(false);
            bar.set_size_request(180, -1);
            if let Some(progress) = task.progress {
                bar.set_fraction((progress as f64 / 100.0).clamp(0.0, 1.0));
            }
            cell.append(&text);
            cell.append(&bar);
            // ⑯轮（Q-P24）：取消按钮（**仅非终态**可点；终态禁发取消请求）。
            let cancel = Button::with_label("取消");
            cancel.add_css_class("hermitix-btn-ghost");
            let cancellable = hermitix_core::router::transcode_task_cancellable(&task.status);
            cancel.set_sensitive(cancellable);
            if cancellable {
                let for_cancel = self.clone();
                let task_id = task.task_id.clone();
                cancel.connect_clicked(move |_| {
                    for_cancel.request(MediaRequest::CancelTranscode {
                        task_id: task_id.clone(),
                    });
                });
            }
            cell.append(&cancel);
            let list_row = gtk4::ListBoxRow::new();
            list_row.set_selectable(false);
            list_row.set_child(Some(&cell));
            self.tasks_list.append(&list_row);
        }
        self.count_label
            .set_text(&format!("共 {} 个任务", tasks.len()));
    }

    /// 渲染档位**只读**列表（点选用于提交；无编辑控件）。
    fn render_profiles(&self, profiles: &[TranscodeProfileData]) {
        while let Some(child) = self.profiles_list.first_child() {
            self.profiles_list.remove(&child);
        }
        for profile in profiles {
            let button = Button::with_label(&transcode_profile_text(profile));
            button.add_css_class("hermitix-chip");
            let for_pick = self.clone();
            let profile_id = profile.id.clone();
            button.connect_clicked(move |_| {
                *for_pick.selected_profile.borrow_mut() = Some(profile_id.clone());
                // Button 设文案走 `ButtonExt::set_label`（`Button::set_text` 是构建器同名）。
                for_pick.profile_button.set_label("已选档位");
            });
            let list_row = gtk4::ListBoxRow::new();
            list_row.set_selectable(false);
            list_row.set_child(Some(&button));
            self.profiles_list.append(&list_row);
        }
    }
}

/// 转码任务文案（纯函数，可单测）：`条目 · 档位 · 状态 · 进度%`。
///
/// 进度未知 → **不显示进度段**（禁 0% 冒充未知）；失败原因 → 追加。
pub fn transcode_task_text(task: &TranscodeTaskData) -> String {
    let mut parts: Vec<String> = Vec::new();
    if let Some(item_id) = task.item_id.as_deref().filter(|s| !s.is_empty()) {
        parts.push(item_id.to_string());
    }
    if let Some(profile) = task.profile.as_deref().filter(|s| !s.is_empty()) {
        parts.push(profile.to_string());
    }
    parts.push(task.status.clone());
    if let Some(progress) = task.progress {
        parts.push(format!("{progress}%"));
    }
    if let Some(error) = task.error_msg.as_deref().filter(|s| !s.trim().is_empty()) {
        parts.push(format!("错误：{error}"));
    }
    parts.join(" · ")
}

/// 档位文案（纯函数，可单测）：`名 · 类型`（缺项跳过，禁空片段）。
pub fn transcode_profile_text(profile: &TranscodeProfileData) -> String {
    let mut parts: Vec<String> = Vec::new();
    if let Some(name) = profile.name.as_deref().filter(|s| !s.trim().is_empty()) {
        parts.push(name.to_string());
    }
    if let Some(kind) = profile.kind.as_deref().filter(|s| !s.trim().is_empty()) {
        parts.push(kind.to_string());
    }
    if parts.is_empty() {
        parts.push(profile.id.clone());
    }
    parts.join(" · ")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// ⑮轮：任务文案（正例 + 反例：进度未知 → 不显示百分比，禁 0 冒充）。
    #[test]
    fn transcode_task_text_skips_unknown_progress() {
        let known = TranscodeTaskData {
            task_id: "t1".to_string(),
            item_id: Some("m1".to_string()),
            profile: Some("720p".to_string()),
            status: "running".to_string(),
            progress: Some(64),
            error_msg: None,
        };
        let text = transcode_task_text(&known);
        assert!(text.contains("m1"), "{}", text);
        assert!(text.contains("64%"), "{}", text);
        // 反例：进度未知 → 无百分比段。
        let unknown = TranscodeTaskData {
            task_id: "t2".to_string(),
            item_id: Some("m2".to_string()),
            profile: None,
            status: "queued".to_string(),
            progress: None,
            error_msg: None,
        };
        assert_eq!(
            transcode_task_text(&unknown),
            "m2 · queued",
            "未知进度不得显示 0%"
        );
    }

    /// ⑮轮：档位文案（缺项跳过；全缺回落 id）。
    #[test]
    fn transcode_profile_text_falls_back_to_id() {
        let named = TranscodeProfileData {
            id: "p1".to_string(),
            name: Some("移动档 720p".to_string()),
            kind: Some("h264".to_string()),
            builtin: true,
        };
        assert_eq!(transcode_profile_text(&named), "移动档 720p · h264");
        let bare = TranscodeProfileData {
            id: "p2".to_string(),
            name: None,
            kind: None,
            builtin: false,
        };
        assert_eq!(transcode_profile_text(&bare), "p2");
    }
}

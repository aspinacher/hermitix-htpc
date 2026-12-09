#![allow(unused_imports)]
//! 媒体下载队列页（`media.downloads`，⑰轮 · 原型 P15 · 05 §1.4 页面地图）。
//!
//! 职责：**全域下载队列视图**（视频/书籍同页同队列；队列唯一性由 app 层进程级单例 engine 保证，
//! ⑯轮）——本页只做**视图 + 动作**，不碰下载实现。
//!
//! 纪律（口径来自原型 P15 + 数据源核验，见补篇十六）：
//! - **只做有源的四项**：队列列表（序号/状态/进度）+ 暂停/恢复/取消 + 「进行中」计数 + 状态文案；
//! - **标题无源** → 用「下载任务 N」序号 + 状态 + 进度（**禁编造文件名**，Q-P29）；
//! - **终态不显示动作钮**（点了没反应 = 假控件）→ 按状态条件显示（core 判据）；
//! - **限速滑杆 / 失败续传 / 三张统计卡不渲染**（Q-P27 / Q-P28 / 无数据源 → 禁假数字）；
//! - 进度总量未知 → **不显示百分比**（禁 0 冒充未知）。

use std::cell::RefCell;
use std::rc::Rc;

use async_channel::Sender;
use gtk4::prelude::*;
use gtk4::{Align, Button, Label, ListBox, Orientation, ProgressBar};

use super::types::{DownloadRowData, MediaEvent, MediaPageContext, MediaRequest};

/// 下载队列页（`media.downloads`）。
#[derive(Clone)]
pub struct DownloadsPage {
    /// 页根（入 media 域的域内栈）。
    pub(crate) page: gtk4::Box,
    /// 页头反馈行。
    pub(crate) hint: Label,
    /// 进行中计数标签。
    pub(crate) active_label: Label,
    /// 队列列表。
    pub(crate) rows_list: ListBox,
    /// 队列数据（渲染用）。
    pub(crate) rows: Rc<RefCell<Vec<DownloadRowData>>>,
    /// 事件通道（app 侧回包）。
    pub(crate) events_sender: Sender<MediaEvent>,
    /// 共享请求通道（app 注入）。
    pub(crate) on_request: super::types::MediaRequestFn,
}

impl DownloadsPage {
    /// 构建下载页（context 提供共享请求通道）。
    pub fn build(context: &MediaPageContext) -> Self {
        let (page, hint) = crate::pages::page_header(
            "离线下载",
            "media.downloads · 全域下载队列（视频/书籍同队列）",
            &[],
        );
        let active_label = Label::new(Some("进行中 0"));
        active_label.set_halign(Align::Start);
        active_label.add_css_class("hermitix-caption");
        page.append(&active_label);
        let rows_list = ListBox::new();
        rows_list.set_selection_mode(gtk4::SelectionMode::None);
        page.append(&rows_list);

        let events_sender = context.events_sender.clone();
        let downloads = Self {
            page,
            hint,
            active_label,
            rows_list,
            rows: Rc::new(RefCell::new(Vec::new())),
            events_sender,
            on_request: context.on_request.clone(),
        };
        downloads.spawn_event_loop(context.events_receiver.clone());
        downloads.start_queue_ticker();
        downloads
    }

    /// 队列 tick（⑰轮）：2s 拉一次队列 → 进度/状态实时更新。
    ///
    /// 范式镜像播放器页位置 tick（glib timeout + 请求驱动）——**不新增常驻事件通道**
    /// （app 层是请求-响应模型）。间隔取 2s（下载进度变化慢于播放位置）。
    fn start_queue_ticker(&self) {
        let ticker = self.clone();
        gtk4::glib::timeout_add_local(std::time::Duration::from_secs(2), move || {
            ticker.request(MediaRequest::LoadDownloads);
            gtk4::glib::ControlFlow::Continue
        });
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

    /// 渲染事件（页面只渲染，不做业务判断）。
    pub(crate) fn apply_event(&self, event: MediaEvent) {
        match event {
            MediaEvent::DownloadRows { rows } => self.render_rows(&rows),
            MediaEvent::Failed { request, message } => {
                self.hint.set_text(&format!("{request}失败：{message}"));
            }
            _ => {}
        }
    }

    /// 渲染队列（每行：序号 + 状态 + 进度 + 按状态的动作钮）。
    fn render_rows(&self, rows: &[DownloadRowData]) {
        *self.rows.borrow_mut() = rows.to_vec();
        while let Some(child) = self.rows_list.first_child() {
            self.rows_list.remove(&child);
        }
        for (index, row) in rows.iter().enumerate() {
            let cell = gtk4::Box::new(Orientation::Horizontal, 8);
            let text = Label::new(Some(&download_row_text(index, row)));
            text.set_halign(Align::Start);
            text.set_hexpand(true);
            text.add_css_class("hermitix-body");
            // 进度条：总量未知 → 不显示百分比（禁 0 冒充未知）。
            let bar = ProgressBar::new();
            bar.set_show_text(false);
            bar.set_size_request(160, -1);
            if let Some(percent) =
                hermitix_core::router::download_progress_percent(row.received, row.total)
            {
                bar.set_fraction(percent / 100.0);
            }
            cell.append(&text);
            cell.append(&bar);
            // 动作钮：按状态给（终态 → 无钮，禁假控件）。
            match hermitix_core::router::download_actions(&row.state) {
                hermitix_core::router::DownloadActions::PauseCancel => {
                    cell.append(&self.action_button("暂停", row.id.clone(), |id| {
                        MediaRequest::PauseDownload { id }
                    }));
                    cell.append(&self.action_button("取消", row.id.clone(), |id| {
                        MediaRequest::CancelDownload { id }
                    }));
                }
                hermitix_core::router::DownloadActions::ResumeCancel => {
                    cell.append(&self.action_button("恢复", row.id.clone(), |id| {
                        MediaRequest::ResumeDownload { id }
                    }));
                    cell.append(&self.action_button("取消", row.id.clone(), |id| {
                        MediaRequest::CancelDownload { id }
                    }));
                }
                hermitix_core::router::DownloadActions::RetryCancel => {
                    cell.append(&self.action_button("续传", row.id.clone(), |id| {
                        MediaRequest::RetryDownload { id }
                    }));
                    cell.append(&self.action_button("取消", row.id.clone(), |id| {
                        MediaRequest::CancelDownload { id }
                    }));
                }
                hermitix_core::router::DownloadActions::None => {}
            }
            let list_row = gtk4::ListBoxRow::new();
            list_row.set_selectable(false);
            list_row.set_child(Some(&cell));
            self.rows_list.append(&list_row);
        }
        self.active_label
            .set_text(&format!("进行中 {}", active_download_count(rows)));
    }

    /// 造一个动作按钮（点后发请求 + 重载队列）。
    ///
    /// `build_request` = 由**该行任务 id**造请求（闭包参数；**禁**「请求当类型模板」的绕路写法，
    /// 也**禁**从共享列表取 id（会取错行））。
    fn action_button(
        &self,
        label: &str,
        task_id: String,
        build_request: impl Fn(String) -> MediaRequest + 'static,
    ) -> Button {
        let button = Button::with_label(label);
        button.add_css_class("hermitix-chip");
        let page = self.clone();
        button.connect_clicked(move |_| {
            page.request(build_request(task_id.clone()));
            // 动作后重载队列（进度/状态已变；**请求驱动**，禁本地猜测状态）。
            page.request(MediaRequest::LoadDownloads);
        });
        button
    }
}

/// 队列行文案（纯函数，可单测）：`下载任务 N · 状态 · 进度%`。
///
/// 总量未知 → **不显示进度段**（禁 0% 冒充未知）；失败原因 → 追加。
pub fn download_row_text(index: usize, row: &DownloadRowData) -> String {
    let mut parts: Vec<String> = Vec::new();
    // ⑱轮（Q-P29）：标题有 → 显示标题；无 → 回落「下载任务 N」序号（**禁编造文件名**）。
    match row.title.as_deref().filter(|t| !t.trim().is_empty()) {
        Some(title) => parts.push(title.to_string()),
        None => parts.push(format!("下载任务 {}", index + 1)),
    }
    parts.push(hermitix_core::router::download_state_text(&row.state));
    if let Some(percent) = hermitix_core::router::download_progress_percent(row.received, row.total)
    {
        parts.push(format!("{:.0}%", percent));
    }
    if let Some(error) = row.error.as_deref().filter(|s| !s.trim().is_empty()) {
        parts.push(format!("错误：{error}"));
    }
    parts.join(" · ")
}

/// 进行中计数（纯函数，可单测）：活动态任务数（终态不计）。
pub fn active_download_count(rows: &[DownloadRowData]) -> usize {
    rows.iter()
        .filter(|row| {
            matches!(
                hermitix_core::router::download_actions(&row.state),
                hermitix_core::router::DownloadActions::PauseCancel
                    | hermitix_core::router::DownloadActions::ResumeCancel
            )
        })
        .count()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// ⑰轮：队列行文案（正例 + 反例：总量未知 → 无百分比段，禁 0 冒充）。
    #[test]
    fn download_row_text_skips_unknown_total() {
        let known = DownloadRowData {
            id: "a".to_string(),
            state: "running".to_string(),
            received: 128,
            total: Some(256),
            error: None,
            title: None,
        };
        let text = download_row_text(0, &known);
        assert!(text.contains("下载任务 1"), "{}", text);
        assert!(text.contains("下载中"), "{}", text);
        assert!(text.contains("50%"), "{}", text);
        // 反例：总量未知 → 无百分比段（禁 0% 冒充未知）。
        let unknown = DownloadRowData {
            id: "b".to_string(),
            state: "queued".to_string(),
            received: 0,
            total: None,
            error: None,
            title: None,
        };
        let text = download_row_text(1, &unknown);
        assert!(text.contains("下载任务 2"), "{}", text);
        assert!(text.contains("排队中"), "{}", text);
        assert!(!text.contains("%"), "未知总量不得显示百分比：{}", text);
    }

    /// ⑱轮（Q-P29）：标题有 → 显示标题；无 → 回落「下载任务 N」（**禁编造文件名**）。
    #[test]
    fn download_row_text_prefers_title_and_falls_back_to_index() {
        let titled = DownloadRowData {
            id: "a".to_string(),
            state: "running".to_string(),
            received: 128,
            total: Some(256),
            error: None,
            title: Some("沙丘 3 · 720p".to_string()),
        };
        let text = download_row_text(0, &titled);
        assert!(text.contains("沙丘 3 · 720p"), "{}", text);
        assert!(
            !text.contains("下载任务"),
            "有标题时不得再显示序号：{}",
            text
        );
        // 反例：无标题 → 回落序号（**不是**文件名——禁编造）。
        let untitled = DownloadRowData {
            id: "b".to_string(),
            state: "queued".to_string(),
            received: 0,
            total: None,
            error: None,
            title: None,
        };
        let text = download_row_text(1, &untitled);
        assert!(text.contains("下载任务 2"), "{}", text);
        assert!(!text.contains(".part"), "禁编造文件名：{}", text);
    }

    /// ⑰轮：进行中计数（活动态计入，终态不计）。
    #[test]
    fn active_download_count_counts_only_active_tasks() {
        let rows = vec![
            DownloadRowData {
                id: "a".to_string(),
                state: "running".to_string(),
                received: 0,
                total: None,
                error: None,
                title: None,
            },
            DownloadRowData {
                id: "b".to_string(),
                state: "paused".to_string(),
                received: 0,
                total: None,
                error: None,
                title: None,
            },
            DownloadRowData {
                id: "c".to_string(),
                state: "done".to_string(),
                received: 0,
                total: None,
                error: None,
                title: None,
            },
            DownloadRowData {
                id: "d".to_string(),
                state: "failed".to_string(),
                received: 0,
                total: None,
                error: None,
                title: None,
            },
        ];
        assert_eq!(active_download_count(&rows), 2, "终态不得计入进行中");
    }
}

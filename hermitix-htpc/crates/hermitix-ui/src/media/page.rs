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

impl MediaPage {
    pub(crate) fn open_new_row(&self, parent: Option<String>) {
        let hint = match parent.as_deref().and_then(|id| {
            self.categories
                .borrow()
                .iter()
                .find(|c| c.id == id)
                .map(|c| c.name.clone())
        }) {
            Some(name) => new_category_hint(Some(&name)),
            None => new_category_hint(None),
        };
        *self.new_parent.borrow_mut() = parent;
        self.new_context.set_text(&hint);
        self.new_entry.set_text("");
        self.new_row.set_visible(true);
        self.rename_row.set_visible(false);
    }

    pub(crate) fn open_rename_row(&self, id: &str) {
        let Some(name) = self
            .categories
            .borrow()
            .iter()
            .find(|c| c.id == id)
            .map(|c| c.name.clone())
        else {
            return;
        };
        *self.rename_id.borrow_mut() = Some(id.to_string());
        self.rename_entry.set_text(&name);
        self.rename_row.set_visible(true);
        self.new_row.set_visible(false);
    }

    pub(crate) fn submit_new(&self) {
        let name = self.new_entry.text().to_string();
        if let Some(message) = validate_category_name(&name) {
            self.hint.set_text(&message);
            return;
        }
        let parent = self.new_parent.borrow().clone();
        self.close_inline_rows();
        self.request(MediaRequest::CreateCategory {
            name,
            parent_id: parent,
        });
    }

    pub(crate) fn submit_rename(&self) {
        let Some(id) = self.rename_id.borrow().clone() else {
            return;
        };
        let name = self.rename_entry.text().to_string();
        if let Some(message) = validate_category_name(&name) {
            self.hint.set_text(&message);
            return;
        }
        self.close_inline_rows();
        self.request(MediaRequest::RenameCategory { id, name });
    }

    pub(crate) fn close_inline_rows(&self) {
        self.new_row.set_visible(false);
        self.rename_row.set_visible(false);
        *self.new_parent.borrow_mut() = None;
        *self.rename_id.borrow_mut() = None;
    }

    /// 树行删除两步确认：首击翻「确认？」，二击发请求；换目标复位旧按钮。
    pub(crate) fn tree_delete_clicked(&self, id: &str, button: &Button) {
        let current = self.pending_delete.borrow().clone();
        if current.as_deref() == Some(id) {
            if let Some(previous) = self.pending_button.borrow().as_ref() {
                previous.set_label("删除");
            }
            *self.pending_delete.borrow_mut() = None;
            *self.pending_button.borrow_mut() = None;
            self.request(MediaRequest::DeleteCategory { id: id.to_string() });
            return;
        }
        if let Some(previous) = self.pending_button.borrow().as_ref() {
            previous.set_label("删除");
        }
        *self.pending_delete.borrow_mut() = Some(id.to_string());
        *self.pending_button.borrow_mut() = Some(button.clone());
        button.set_label("确认？");
    }

    pub(crate) fn filter_by(&self, category_id: Option<String>) {
        *self.current_filter.borrow_mut() = category_id.clone();
        self.request(MediaRequest::FilterByCategory { category_id });
    }

    pub(crate) fn toggle_select_all(&self) {
        let next = !self.all_selected.get();
        self.reset_delete_confirm();
        self.suppress_toggle.set(true);
        let mut child = self.items_list.first_child();
        while let Some(widget) = child {
            if let Ok(row) = widget.clone().downcast::<gtk4::ListBoxRow>() {
                if let Some(check) = row.child().and_then(|c| c.downcast::<CheckButton>().ok()) {
                    check.set_active(next);
                }
            }
            child = widget.next_sibling();
        }
        self.suppress_toggle.set(false);
        let mut ids = self.selected_ids.borrow_mut();
        ids.clear();
        if next {
            let items = self.item_rows.borrow().clone();
            ids.extend(items.into_iter().map(|item| item.id));
        }
        drop(ids);
        self.all_selected.set(next);
        self.select_all_button
            .set_label(if next { "清空" } else { "全选" });
        self.update_selected_label();
    }

    pub(crate) fn submit_assign(&self) {
        let Some(target) = self.selected_target() else {
            return;
        };
        let selected = self.selected_ids.borrow().clone();
        let order: Vec<String> = self
            .item_rows
            .borrow()
            .iter()
            .filter(|item| selected.contains(&item.id))
            .map(|item| item.id.clone())
            .collect();
        if order.is_empty() {
            self.hint.set_text("未选择任何条目");
            return;
        }
        self.request(MediaRequest::Assign {
            media_ids: order,
            category_id: Some(target),
        });
    }

    /// 批量删除两步确认（C-2 + D-C-07）：首击翻「确认？」，二击才发请求；
    /// 任何其它事件或勾选变动都复位确认态（防陈旧「确认？」误触）。
    pub(crate) fn submit_delete(&self) {
        if !self.delete_pending.get() {
            self.delete_pending.set(true);
            self.delete_button.set_label("确认？");
            return;
        }
        self.reset_delete_confirm();
        let selected = self.selected_ids.borrow().clone();
        let order: Vec<String> = self
            .item_rows
            .borrow()
            .iter()
            .filter(|item| selected.contains(&item.id))
            .map(|item| item.id.clone())
            .collect();
        if order.is_empty() {
            self.hint.set_text("未选择任何条目");
            return;
        }
        self.request(MediaRequest::DeleteItems { media_ids: order });
    }

    /// 复位批量删除两步确认（label 回「批量删除」；幂等）。
    pub(crate) fn reset_delete_confirm(&self) {
        if self.delete_pending.replace(false) {
            self.delete_button.set_label("批量删除");
        }
    }

    /// 批量目标（DropDown 索引 → 分类 id）；无分类可用时显式反馈并放弃。
    pub(crate) fn selected_target(&self) -> Option<String> {
        let ids = self.target_ids.borrow();
        if ids.is_empty() {
            self.hint.set_text("暂无可用分类（请先新建或刷新）");
            return None;
        }
        let index = self.target_dropdown.selected() as usize;
        ids.get(index).cloned()
    }

    /// 播放入口（M7-播放入口批①）：**行级**播放（原型 P7 剧集行「播放」同构），
    /// 作用于本行条目；空白 id 客户端拦截，**不发必失败请求**。
    /// 打开域内路由页（⑮轮 · 转码任务 / 观看历史）：
    ///
    /// 动作：先发对应加载请求（回包经**共享事件通道**广播 → 目标页渲染）
    /// + 导航到目标域内路由页（经⑪轮导航共享槽）。
    pub(crate) fn open_domain_page(&self, request: MediaRequest, route: &str) {
        self.request(request);
        let navigate = self.navigate_slot.borrow().clone();
        if let Some(navigate) = navigate {
            navigate(route);
        }
    }

    /// 加载详情（⑭轮）：发 `LoadDetail` 请求 + 导航到域内路由页 `media.detail`。
    ///
    /// 回包经**共享事件通道**广播（⑭轮）→ 详情页渲染；本页不消费该事件。
    pub(crate) fn load_detail(&self, media_id: &str) {
        self.request(MediaRequest::LoadDetail {
            media_id: media_id.to_string(),
        });
        // 导航到详情页（经⑪轮导航共享槽 → `win.navigate` 单一收口）。
        let navigate = self.navigate_slot.borrow().clone();
        if let Some(navigate) = navigate {
            navigate("media.detail");
        }
    }

    pub(crate) fn play_item(&self, media_id: &str) {
        // ⑪轮：本次播放由本页发起 → 置「待切播放器页」标志（播放成功后切 `media.player`）。
        self.pending_player_route.set(true);
        if let Some(message) = validate_play_target(media_id) {
            self.hint.set_text(&message);
            return;
        }
        self.hint
            .set_text(&playback_state_text(true, None, Some(media_id)));
        self.request(MediaRequest::Play {
            media_id: media_id.to_string(),
        });
    }

    pub(crate) fn card_toggled(&self, id: &str, active: bool) {
        if self.suppress_toggle.get() {
            return;
        }
        self.reset_delete_confirm();
        let mut ids = self.selected_ids.borrow_mut();
        if active {
            ids.insert(id.to_string());
        } else {
            ids.remove(id);
        }
        drop(ids);
        let total = self.item_rows.borrow().len();
        let selected = self.selected_ids.borrow().len();
        let all = total > 0 && selected == total;
        self.all_selected.set(all);
        self.select_all_button
            .set_label(if all { "清空" } else { "全选" });
        self.update_selected_label();
    }

    pub(crate) fn update_selected_label(&self) {
        let selected = self.selected_ids.borrow().len();
        let total = self.item_rows.borrow().len();
        self.selected_label
            .set_text(&selected_summary(selected, total));
    }

    pub(crate) fn apply_event(&self, event: MediaEvent) {
        self.reset_delete_confirm();
        match event {
            // ㊿+3轮（Q-P17c-B）：章节事件由**详情页**消费（媒体库页忽略，禁跨页误渲染）。
            MediaEvent::ChaptersLoaded { .. } => {}
            MediaEvent::Loaded {
                categories,
                items,
                stats,
            } => {
                *self.categories.borrow_mut() = categories;
                *self.item_rows.borrow_mut() = items;
                *self.stat_rows.borrow_mut() = stats;
                self.selected_ids.borrow_mut().clear();
                self.all_selected.set(false);
                self.select_all_button.set_label("全选");
                *self.pending_delete.borrow_mut() = None;
                *self.pending_button.borrow_mut() = None;
                self.render_tree();
                self.rebuild_targets();
                self.render_items();
                self.render_stats();
                let total = self.item_rows.borrow().len();
                let count = self.categories.borrow().len();
                let stats_count = self.stat_rows.borrow().len();
                self.hint.set_text(&format!(
                    "已加载：{count} 个分类 / {total} 个条目 / {stats_count} 行统计"
                ));
            }
            MediaEvent::TreeChanged { categories } => {
                *self.categories.borrow_mut() = categories;
                self.render_tree();
                self.rebuild_targets();
                self.hint.set_text("分类已更新");
            }
            MediaEvent::ItemsChanged { items } => {
                *self.item_rows.borrow_mut() = items;
                self.render_items();
            }
            MediaEvent::AssignDone { report, items } => {
                *self.item_rows.borrow_mut() = items;
                self.selected_ids.borrow_mut().clear();
                self.all_selected.set(false);
                self.select_all_button.set_label("全选");
                self.render_items();
                self.hint
                    .set_text(&format!("批量归类：{}", format_assign_report(&report)));
            }
            MediaEvent::DeleteDone { report, items } => {
                *self.item_rows.borrow_mut() = items;
                self.selected_ids.borrow_mut().clear();
                self.all_selected.set(false);
                self.select_all_button.set_label("全选");
                self.render_items();
                self.hint
                    .set_text(&format!("批量删除：{}", format_assign_report(&report)));
            }
            MediaEvent::PlaybackState {
                playing,
                media_id,
                position_secs: _,
                duration_secs: _,
                cache_secs: _,
                // ㉛轮（Q-P45）：缓冲态（媒体库页不消费，仅需模式完整）。
                buffering: _,
            } => {
                let title = media_id.as_ref().and_then(|id| {
                    self.item_rows
                        .borrow()
                        .iter()
                        .find(|item| &item.id == id)
                        .map(|item| item.title.clone())
                });
                self.hint.set_text(&playback_state_text(
                    playing,
                    title.as_deref(),
                    media_id.as_deref(),
                ));
                // ⑪轮：播放控制行已迁到播放器页（`media.player`）——媒体库页只留播放态标志。
                self.playing.set(playing);
                // ⑪轮：本页发起的播放成功 → 切到播放器页（原型 P8 是播放后的主界面）。
                // 只在**本页发起**时切（标志位），避免外部触发的播放把用户从别的页拽走；
                // 导航槽空（壳层未回填）→ 不切（禁假跳转）。
                if playing && self.pending_player_route.replace(false) {
                    let navigate = self.navigate_slot.borrow().clone();
                    if let Some(navigate) = navigate {
                        navigate("media.player");
                    }
                }
            }
            MediaEvent::PlayerAvailability { .. }
            | MediaEvent::PlaybackTitle { .. }
            | MediaEvent::SubtitleState { .. }
            | MediaEvent::FullscreenState { .. }
            | MediaEvent::AudioState { .. }
            | MediaEvent::DownloadRows { .. }
            | MediaEvent::TranscodeTasks { .. }
            | MediaEvent::TranscodeProfiles { .. }
            | MediaEvent::HistoryRows { .. } => {
                // ⑮/⑰轮：转码/历史/下载事件由各自页面承载。
            }
            MediaEvent::DetailLoaded { .. } => {
                // ⑭轮：详情数据由详情页承载（媒体库页不渲染）。
            }
            MediaEvent::BookmarksLoaded { .. } => {
                // ㊲轮（Q-P17d）：书签列表由详情页承载（媒体库页不渲染）。
            }
            MediaEvent::VersionsLoaded { .. } => {
                // ㊷轮（Q-P17b）：版本列表由详情页承载（媒体库页不渲染）。
            }
            MediaEvent::PlaybackControl { .. } => {
                // ⑪轮：控制回显由播放器页承载（媒体库页无控制行）。
            }
            MediaEvent::Failed { request, message } => {
                self.hint.set_text(&failure_feedback(&request, &message));
                // ⑪轮：播放失败 → 清「待切播放器页」标志（否则**下次别的播放**成功会误切页）。
                self.pending_player_route.set(false);
            }
        }
    }
}

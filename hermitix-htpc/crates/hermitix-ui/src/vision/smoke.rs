//! 图片域页 冒烟驱动层（2026-12-07 规则 22 从 vision/page.rs 拆出）：
//! inject_* / activate_* / *_text / *_visible / *_count 等测试与自动化钩子。
//! 规律：冒烟钩子与业务控件分层（impl VisionPage 跨文件追加方法）。

use gtk4::prelude::*;

use super::page::VisionPage;
use super::types::*;
use super::widgets::{count_flowbox_children, count_listbox_children};

impl VisionPage {
    /// 冒烟注入：一页就绪。
    pub fn inject_page(&self, items: Vec<PhotoItem>, appended: bool) {
        self.apply_event(VisionEvent::PageLoaded { items, appended });
    }

    /// 冒烟注入：缩略图就绪（path 可为不存在文件——解码失败路径同证）。
    pub fn inject_thumb(&self, id: &str, path: &str) {
        self.apply_event(VisionEvent::ThumbReady {
            id: id.to_string(),
            path: path.to_string(),
        });
    }

    /// 冒烟注入：详情就绪。
    pub fn inject_detail(&self, detail: PhotoDetailView) {
        self.apply_event(VisionEvent::DetailReady { detail });
    }

    /// 冒烟注入：原图就绪。
    pub fn inject_original(&self, path: &str) {
        self.apply_event(VisionEvent::OriginalReady {
            path: path.to_string(),
        });
    }

    /// 冒烟注入：相册清单。
    pub fn inject_albums(&self, rows: Vec<BrowseRow>) {
        self.apply_event(VisionEvent::AlbumsLoaded { rows });
    }

    /// 冒烟注入：分类清单。
    pub fn inject_categories(&self, rows: Vec<BrowseRow>) {
        self.apply_event(VisionEvent::CategoriesLoaded { rows });
    }

    /// 冒烟注入：筛选已应用（横幅确认态）。
    pub fn inject_filter_applied(&self, kind: FilterKind, id: &str, label: &str) {
        self.apply_event(VisionEvent::FilterApplied {
            kind,
            id: id.to_string(),
            label: label.to_string(),
        });
    }

    /// 冒烟注入：筛选已清除。
    pub fn inject_filter_cleared(&self) {
        self.apply_event(VisionEvent::FilterCleared);
    }

    /// 冒烟驱动：浏览行点击（第 index 行=设筛选请求）。
    pub fn activate_browse_row(&self, index: usize) {
        let rows = self.browse_ids.borrow();
        if let Some((kind, id, label)) = rows.get(index) {
            if *kind == FilterKind::Tag {
                drop(rows);
                self.hint
                    .set_text("标签暂不支持按标签筛选时间线（服务端无过滤端点）");
                return;
            }
            self.request(VisionRequest::SetFilter {
                kind: *kind,
                id: id.clone(),
                label: label.clone(),
            });
        }
    }

    /// 冒烟注入：图库标签清单就绪。
    pub fn inject_gallery_tags(&self, rows: Vec<BrowseRow>) {
        self.apply_event(VisionEvent::GalleryTagsLoaded { rows });
    }

    /// 冒烟注入：标签写操作结果（回刷由事件内自发）。
    pub fn inject_tag_mutated(&self, op: &str) {
        self.apply_event(VisionEvent::TagMutated { op: op.to_string() });
    }
    /// 冒烟注入：上传态三态。
    pub fn inject_upload_started(&self, name: &str) {
        self.apply_event(VisionEvent::UploadStarted {
            name: name.to_string(),
        });
    }

    pub fn inject_upload_done(&self, name: &str, photo_id: &str) {
        self.apply_event(VisionEvent::UploadDone {
            name: name.to_string(),
            photo_id: photo_id.to_string(),
        });
    }

    pub fn inject_upload_failed(&self, name: &str, message: &str) {
        self.apply_event(VisionEvent::UploadFailed {
            name: name.to_string(),
            message: message.to_string(),
        });
    }

    pub fn upload_status_text(&self) -> String {
        self.upload_status.text().to_string()
    }

    /// 冒烟注入：回收站清单。
    pub fn inject_trash(&self, rows: Vec<TrashRowView>) {
        self.apply_event(VisionEvent::TrashLoaded { rows });
    }

    /// 冒烟注入：删除/还原/清理结果。
    pub fn inject_photo_deleted(&self, id: &str) {
        self.apply_event(VisionEvent::PhotoDeleted { id: id.to_string() });
    }

    pub fn inject_photo_restored(&self, id: &str, notice: &str) {
        self.apply_event(VisionEvent::PhotoRestored {
            id: id.to_string(),
            notice: notice.to_string(),
        });
    }

    pub fn inject_purge_done(&self, count: u64) {
        self.apply_event(VisionEvent::PurgeDone { count });
    }

    /// 冒烟驱动：查看器删除按钮（两步确认第一次=武装，第二次才发请求）。
    pub fn activate_viewer_delete(&self) {
        self.viewer_delete.emit_clicked();
    }

    pub fn delete_button_armed(&self) -> bool {
        self.delete_armed.get()
    }

    pub fn delete_button_label(&self) -> String {
        self.viewer_delete
            .label()
            .map(|text| text.to_string())
            .unwrap_or_default()
    }

    /// 冒烟驱动：模式按钮（相册/分类）。
    pub fn activate_albums(&self) {
        self.albums_button.emit_clicked();
    }

    pub fn activate_categories(&self) {
        self.categories_button.emit_clicked();
    }

    pub fn current_mode(&self) -> ViewMode {
        self.mode.get()
    }

    pub fn browse_row_count(&self) -> usize {
        count_listbox_children(&self.browse_list)
    }

    pub fn browse_title_text(&self) -> String {
        self.browse_title.text().to_string()
    }

    pub fn filter_visible(&self) -> bool {
        self.filter_banner.is_visible()
    }

    pub fn filter_text(&self) -> String {
        self.filter_label.text().to_string()
    }

    /// 冒烟注入：失败回传。
    pub fn inject_failed(&self, request: &str, message: &str) {
        self.apply_event(VisionEvent::Failed {
            request: request.to_string(),
            message: message.to_string(),
        });
    }

    /// 打开第 index 个磁贴（冒烟驱动查看器请求路径）。
    pub fn activate_tile(&self, index: usize) {
        let id = self.tile_ids.borrow().get(index).cloned();
        if let Some(id) = id {
            *self.viewer_id.borrow_mut() = Some(id.clone());
            self.request(VisionRequest::OpenPhoto { id });
        }
    }

    /// 加载更多（冒烟驱动翻页按钮）。
    pub fn activate_load_more(&self) {
        self.more_button.emit_clicked();
    }

    pub fn tile_count(&self) -> usize {
        count_flowbox_children(&self.grid)
    }

    pub fn loaded_count(&self) -> usize {
        self.items.borrow().len()
    }

    pub fn count_text(&self) -> String {
        self.count_label.text().to_string()
    }

    pub fn feedback_text(&self) -> String {
        self.hint.text().to_string()
    }

    pub fn viewer_visible(&self) -> bool {
        self.viewer.is_visible()
    }

    /// 当前查看器照片 id（None=查看器未开/无 id）。
    pub fn viewer_photo_id(&self) -> Option<String> {
        self.viewer_id.borrow().clone()
    }

    /// 查看器详情行文案（冒烟断言用）。
    pub fn viewer_detail_text(&self) -> String {
        self.viewer_detail.text().to_string()
    }

    pub fn exhausted(&self) -> bool {
        *self.exhausted.borrow()
    }
}

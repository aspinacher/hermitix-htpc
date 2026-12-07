//! 图片域页 展示渲柃层（2026-12-07 规则 22 从 vision/page.rs 拆出）：
//! 选中态/浏览渲柃/时间线/筛选幅幼/磁贴图像。impl VisionPage 跨文件追加方法。

use gtk4::prelude::*;

use super::page::VisionPage;
use super::types::*;
use super::widgets::{clear_listbox, set_picture_from_file};

impl VisionPage {
    /// 选中/取消选中（同步计数与磁贴勾标）。
    pub(crate) fn toggle_selected(&self, id: &str) {
        let mut selected = self.selected_ids.borrow_mut();
        let now_selected = if let Some(pos) = selected.iter().position(|item| item == id) {
            selected.remove(pos);
            false
        } else {
            selected.push(id.to_string());
            true
        };
        drop(selected);
        let count = self.selected_ids.borrow().len();
        self.batch_count_label.set_text(&batch_count_line(count));
        self.set_tile_selected_mark(id, now_selected);
    }

    /// 磁贴勾标（caption 前缀 ✓ ；复用磁贴内层 Label）。
    pub(crate) fn set_tile_selected_mark(&self, id: &str, selected: bool) {
        let index = {
            let ids = self.tile_ids.borrow();
            ids.iter().position(|tile| tile == id)
        };
        let Some(index) = index else { return };
        let Some(child) = self.grid.child_at_index(index as i32) else {
            return;
        };
        let Some(tile) = child
            .child()
            .and_then(|inner| inner.downcast::<gtk4::Box>().ok())
        else {
            return;
        };
        let Some(first) = tile.first_child() else {
            return;
        };
        let Ok(label) = first.downcast::<gtk4::Label>() else {
            return;
        };
        let item = {
            let items = self.items.borrow();
            items.iter().find(|item| item.id == id).cloned()
        };
        if let Some(item) = item {
            let prefix = if selected { "✓ " } else { "" };
            label.set_text(&format!("{prefix}{}", tile_caption(&item)));
        }
    }

    /// 多选态同步（批量条显隐 + 选中集清空 + 计数行 + 按钮文案复位）。
    pub(crate) fn sync_select_mode(&self) {
        let on = self.selecting.get();
        self.batch_bar.set_visible(on);
        if !on {
            self.selected_ids.borrow_mut().clear();
            self.delete_armed.set(false);
            self.batch_delete_button.set_label("批量删除");
        }
        let count = self.selected_ids.borrow().len();
        self.batch_count_label.set_text(&batch_count_line(count));
    }

    /// 选中集快照（多选态外=None；调用方负责空集引导）。
    pub(crate) fn selected_snapshot(&self) -> Option<Vec<String>> {
        self.selecting
            .get()
            .then(|| self.selected_ids.borrow().clone())
    }

    /// 放映叠加层显隐（显=盖网格；隐=回网格）。
    pub(crate) fn show_slideshow(&self) {
        self.mode.set(ViewMode::Slideshow);
        self.slideshow_bar.set_visible(true);
    }

    pub(crate) fn hide_slideshow(&self) {
        self.slideshow_bar.set_visible(false);
        if self.mode.get() == ViewMode::Slideshow {
            self.mode.set(ViewMode::Timeline);
        }
    }
    /// 回收站渲染（行=镜像信息 + 行内还原按钮；删除态无查看器）。
    pub(crate) fn show_trash(&self, rows: Vec<TrashRowView>) {
        self.mode.set(ViewMode::Trash);
        self.grid.set_visible(false);
        self.more_button.set_visible(false);
        self.browse_list.set_visible(true);
        self.browse_title.set_visible(true);
        self.browse_title
            .set_text("回收站 · 本地镜像（还原仅元数据级，D-VIS-01）");
        clear_listbox(&self.browse_list);
        self.browse_ids.borrow_mut().clear();
        if rows.is_empty() {
            self.browse_title
                .set_text(&browse_empty_text(ViewMode::Trash));
            return;
        }
        for row in &rows {
            let item = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
            item.set_margin_start(8);
            item.set_margin_end(8);
            item.set_margin_top(4);
            item.set_margin_bottom(4);
            let label = gtk4::Label::new(Some(&trash_row_line(row)));
            label.set_halign(gtk4::Align::Start);
            label.set_hexpand(true);
            label.add_css_class("hermitix-body");
            item.append(&label);
            let restore = gtk4::Button::with_label("还原");
            restore.add_css_class("hermitix-btn-ghost");
            let page_for_restore = self.clone();
            let restore_id = row.id.clone();
            restore.connect_clicked(move |_| {
                page_for_restore.request(VisionRequest::RestorePhoto {
                    id: restore_id.clone(),
                });
            });
            item.append(&restore);
            let list_row = gtk4::ListBoxRow::new();
            list_row.set_selectable(false);
            list_row.set_child(Some(&item));
            self.browse_list.append(&list_row);
            // 回收站行无点击语义（不能查看已删原图）：browse_ids 登记 kind=Album 仅供索引对齐。
            self.browse_ids
                .borrow_mut()
                .push((FilterKind::Album, row.id.clone(), String::new()));
        }
        // 清理过期入口（列表尾部单列）。
        let purge_row = gtk4::ListBoxRow::new();
        purge_row.set_selectable(false);
        let purge_box = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
        purge_box.set_margin_start(8);
        purge_box.set_margin_end(8);
        purge_box.set_margin_top(4);
        purge_box.set_margin_bottom(4);
        let purge_btn = gtk4::Button::with_label("清理已到期镜像");
        purge_btn.add_css_class("hermitix-btn-ghost");
        let page_for_purge = self.clone();
        purge_btn.connect_clicked(move |_| {
            page_for_purge.request(VisionRequest::PurgeExpired);
        });
        purge_box.append(&purge_btn);
        purge_row.set_child(Some(&purge_box));
        self.browse_list.append(&purge_row);
    }

    /// 浏览模式渲染（标题 + 行清单；重oading 前清空旧行）。
    pub(crate) fn show_browse(&self, mode: ViewMode, rows: Vec<BrowseRow>) {
        self.mode.set(mode);
        self.grid.set_visible(false);
        self.more_button.set_visible(false);
        self.browse_list.set_visible(true);
        self.browse_title.set_visible(true);
        self.browse_title.set_text(match mode {
            ViewMode::Albums => "相册（点击按相册筛选）",
            ViewMode::Tags => "标签（删除走行内按钮；照片打标签在查看器）",
            ViewMode::Categories => "分类（点击按分类筛选）",
            ViewMode::Timeline | ViewMode::Trash => "",
            ViewMode::Slideshow => "",
        });
        clear_listbox(&self.browse_list);
        self.browse_ids.borrow_mut().clear();
        if rows.is_empty() {
            self.browse_title.set_text(&browse_empty_text(mode));
            return;
        }
        for row in &rows {
            let item = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
            item.set_margin_start(8);
            item.set_margin_end(8);
            item.set_margin_top(4);
            item.set_margin_bottom(4);
            let label = gtk4::Label::new(Some(&match mode {
                ViewMode::Tags => tag_line(row),
                ViewMode::Categories => category_line(row),
                _ => album_line(row),
            }));
            label.set_halign(gtk4::Align::Start);
            label.set_hexpand(true);
            label.add_css_class("hermitix-body");
            item.append(&label);
            // 标签行内删除钮（域 delete_tag；行序即 browse_ids 序，取 id 免选择态）。
            if mode == ViewMode::Tags {
                let tag_id = row.id.clone();
                let for_del = self.clone();
                let del = gtk4::Button::with_label("删除");
                del.add_css_class("hermitix-btn-ghost");
                del.connect_clicked(move |_| {
                    for_del.request(VisionRequest::DeleteGalleryTag {
                        tag_id: tag_id.clone(),
                    });
                });
                item.append(&del);
            }
            let list_row = gtk4::ListBoxRow::new();
            list_row.set_selectable(false);
            list_row.set_child(Some(&item));
            self.browse_list.append(&list_row);
            let kind = match mode {
                ViewMode::Categories => FilterKind::Category,
                ViewMode::Tags => FilterKind::Tag,
                _ => FilterKind::Album,
            };
            self.browse_ids
                .borrow_mut()
                .push((kind, row.id.clone(), row.name.clone()));
        }
    }

    /// 回时间线模式（筛选应用/清除/刷新后；横幅与清除由 filter 状态驱动）。
    pub(crate) fn show_timeline(&self) {
        self.mode.set(ViewMode::Timeline);
        self.grid.set_visible(true);
        self.more_button.set_visible(true);
        self.browse_list.set_visible(false);
        self.browse_title.set_visible(false);
    }

    /// 筛选横幅刷新（None=隐藏）。
    pub(crate) fn sync_filter_banner(&self) {
        let filter = self.filter.borrow();
        match filter_banner(filter.as_ref().map(|(_, _, label)| label.as_str())) {
            Some(text) => {
                self.filter_label.set_text(&text);
                self.filter_banner.set_visible(true);
            }
            None => self.filter_banner.set_visible(false),
        }
    }

    /// 磁贴换图（序号解析 → Picture 替换占位 caption；解码失败显式反馈）。
    pub(crate) fn set_tile_image(&self, id: &str, path: &str) {
        let index = {
            let ids = self.tile_ids.borrow();
            ids.iter().position(|tile| tile == id)
        };
        let Some(index) = index else { return };
        let Some(child) = self.grid.child_at_index(index as i32) else {
            return;
        };
        // FlowBox 子件是 FlowBoxChild 包装：取内层 widget 才是磁贴 Box。
        let Some(tile) = child
            .child()
            .and_then(|inner| inner.downcast::<gtk4::Box>().ok())
        else {
            return;
        };
        let picture = gtk4::Picture::new();
        picture.set_hexpand(true);
        picture.set_vexpand(true);
        picture.set_can_shrink(true);
        picture.add_css_class("hermitix-photo-thumb");
        if set_picture_from_file(&picture, path) {
            // 保留 caption（首子），图插到最前。
            if let Some(first) = tile.first_child() {
                tile.remove(&first);
                tile.append(&first);
            }
            tile.prepend(&picture);
        } else {
            self.hint
                .set_text(&format!("缩略图解码失败（{id}）：原图仍可查看"));
        }
    }
}

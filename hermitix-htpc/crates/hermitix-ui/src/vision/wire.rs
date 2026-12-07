//! 图片域页 接线层（2026-12-07 规则 22 从 vision/page.rs 拆出）：
//! wire_* 接线族（工具区/放插/相册/分类/标签/批量）+ wire 主装配。impl VisionPage 跨文件追加。

use gtk4::prelude::*;

use super::page::{current_album_filter, current_category_filter, BrowseButtons, VisionPage};
use super::types::*;

impl VisionPage {
    /// M7-a 相册批接线（新建/重命名/删除；重命名与删除的目标=当前筛选相册）。
    pub(crate) fn wire_album_tools(&self) {
        let for_create = self.clone();
        let entry_for_create = self.album_name_entry.clone();
        self.create_album_button.connect_clicked(move |_| {
            match album_name_guard(&entry_for_create.text()) {
                Some(name) => for_create.request(VisionRequest::CreateAlbum { name }),
                None => for_create.hint.set_text("相册名字不能为空（未发起请求）"),
            }
        });
        // 重命名/删除对当前筛选相册（相册浏览行点击=筛选，banner 即目标）。
        let for_rename = self.clone();
        let entry_for_rename = self.album_name_entry.clone();
        self.rename_album_button.connect_clicked(move |_| {
            let name = entry_for_rename.text().to_string();
            match (current_album_filter(&for_rename), album_name_guard(&name)) {
                (Some(id), Some(name)) => {
                    for_rename.request(VisionRequest::RenameAlbum { id, name })
                }
                (None, _) => for_rename.hint.set_text("请先点选一个相册（相册列表行）"),
                (_, None) => for_rename.hint.set_text("新相册名不能为空（未发起请求）"),
            }
        });
        let for_delete = self.clone();
        self.delete_album_button.connect_clicked(move |_| {
            match current_album_filter(&for_delete) {
                Some(id) => for_delete.request(VisionRequest::DeleteAlbum { id }),
                None => for_delete.hint.set_text("请先点选一个相册（相册列表行）"),
            }
        });
        // M7-b membership：查看器照片 ↔ 当前筛选相册。
        let for_add = self.clone();
        self.add_to_album_button.connect_clicked(move |_| {
            let album = current_album_filter(&for_add);
            let photo = for_add.viewer_id.borrow().clone();
            match membership_target(album, photo) {
                Some((album_id, photo_id)) => {
                    for_add.request(VisionRequest::AddPhotoToAlbum { album_id, photo_id })
                }
                None => {
                    let msg = membership_hint(
                        current_album_filter(&for_add),
                        for_add.viewer_id.borrow().clone(),
                    );
                    for_add.hint.set_text(&msg);
                }
            }
        });
        let for_remove = self.clone();
        self.remove_from_album_button.connect_clicked(move |_| {
            let album = current_album_filter(&for_remove);
            let photo = for_remove.viewer_id.borrow().clone();
            match membership_target(album, photo) {
                Some((album_id, photo_id)) => {
                    for_remove.request(VisionRequest::RemovePhotoFromAlbum { album_id, photo_id })
                }
                None => {
                    let msg = membership_hint(
                        current_album_filter(&for_remove),
                        for_remove.viewer_id.borrow().clone(),
                    );
                    for_remove.hint.set_text(&msg);
                }
            }
        });
    }

    /// M7-f 放映批接线（开始/切换/步进/退出 + 500ms tick；UI 不识放映语义）。
    pub(crate) fn wire_slideshow(&self) {
        let for_start = self.clone();
        self.slideshow_start_button.connect_clicked(move |_| {
            for_start.slideshow_ticking.set(true);
            for_start.request(VisionRequest::StartSlideshow);
        });
        let for_toggle = self.clone();
        self.slideshow_toggle_button.connect_clicked(move |_| {
            for_toggle.request(VisionRequest::SlideshowToggle);
        });
        let for_prev = self.clone();
        self.slideshow_prev_button.connect_clicked(move |_| {
            for_prev.request(VisionRequest::SlideshowStep { forward: false });
        });
        let for_next = self.clone();
        self.slideshow_next_button.connect_clicked(move |_| {
            for_next.request(VisionRequest::SlideshowStep { forward: true });
        });
        let for_stop = self.clone();
        self.slideshow_stop_button.connect_clicked(move |_| {
            for_stop.slideshow_ticking.set(false);
            for_stop.request(VisionRequest::SlideshowStop);
        });
        // 配置变更即提交（共用一个提交动作；v1 下次开始放映生效）。
        let for_cfg = self.clone();
        let interval_for_cfg = self.config_interval.clone();
        let order_for_cfg = self.config_order.clone();
        let loop_for_cfg = self.config_loop.clone();
        let captions_for_cfg = self.config_captions.clone();
        let submit_cfg = move || {
            for_cfg.request(VisionRequest::SlideshowConfig {
                interval_secs: interval_secs_at(interval_for_cfg.selected()),
                shuffle: order_for_cfg.selected() == 1,
                loop_on: loop_for_cfg.is_active(),
                captions_on: captions_for_cfg.is_active(),
                fade: true,
            });
        };
        let submit_for_interval = submit_cfg.clone();
        self.config_interval
            .connect_selected_item_notify(move |_| submit_for_interval());
        let submit_for_order = submit_cfg.clone();
        self.config_order
            .connect_selected_item_notify(move |_| submit_for_order());
        let submit_for_loop = submit_cfg.clone();
        self.config_loop.connect_toggled(move |_| submit_for_loop());
        let submit_for_captions = submit_cfg;
        self.config_captions
            .connect_toggled(move |_| submit_for_captions());
        // tick：放映态且 ticking=Continue；否则一次性 Break（防僵尸计时器）。
        let ticker = self.clone();
        gtk4::glib::timeout_add_local(std::time::Duration::from_millis(500), move || {
            if ticker.slideshow_ticking.get() {
                ticker.request(VisionRequest::SlideshowTick { delta_ms: 500 });
                gtk4::glib::ControlFlow::Continue
            } else {
                gtk4::glib::ControlFlow::Break
            }
        });
    }

    /// M7-e 标签批接线（打标签；目标=查看器照片；空解析=不发起请求）。
    pub(crate) fn wire_tag_tools(&self) {
        let for_tags = self.clone();
        let entry_for_tags = self.tag_name_entry.clone();
        self.add_tags_button.connect_clicked(move |_| {
            let tags = parse_tag_list(&entry_for_tags.text());
            let photo = for_tags.viewer_id.borrow().clone();
            match (photo, tags.is_empty()) {
                (Some(photo_id), false) => {
                    for_tags.request(VisionRequest::AddPhotoTags { photo_id, tags })
                }
                (None, _) => for_tags.hint.set_text("请先打开一张照片（查看器）"),
                (Some(_), true) => for_tags.hint.set_text("标签输入不能为空（未发起请求）"),
            }
        });
    }

    /// M7-d 分类批接线（新建/重命名/删除/打标/去标）。
    pub(crate) fn wire_category_tools(&self) {
        let for_create = self.clone();
        let entry_for_create = self.category_name_entry.clone();
        self.create_category_button.connect_clicked(move |_| {
            match album_name_guard(&entry_for_create.text()) {
                Some(name) => for_create.request(VisionRequest::CreateCategory { name }),
                None => for_create.hint.set_text("分类名字不能为空（未发起请求）"),
            }
        });
        let for_rename = self.clone();
        let entry_for_rename = self.category_name_entry.clone();
        self.rename_category_button.connect_clicked(move |_| {
            let name = entry_for_rename.text().to_string();
            match (
                current_category_filter(&for_rename),
                album_name_guard(&name),
            ) {
                (Some(id), Some(name)) => {
                    for_rename.request(VisionRequest::RenameCategory { id, name })
                }
                (None, _) => for_rename.hint.set_text("请先点选一个分类（分类列表行）"),
                (_, None) => for_rename.hint.set_text("新分类名不能为空（未发起请求）"),
            }
        });
        let for_delete = self.clone();
        self.delete_category_button.connect_clicked(move |_| {
            match current_category_filter(&for_delete) {
                Some(id) => for_delete.request(VisionRequest::DeleteCategory { id }),
                None => for_delete.hint.set_text("请先点选一个分类（分类列表行）"),
            }
        });
        // 打标/去标：目标=当前筛选分类 + 查看器照片（同 membership 语义）。
        let for_mark = self.clone();
        self.mark_category_button.connect_clicked(move |_| {
            let category = current_category_filter(&for_mark);
            let photo = for_mark.viewer_id.borrow().clone();
            match membership_target(category, photo) {
                Some((category_id, photo_id)) => {
                    for_mark.request(VisionRequest::MarkPhotoCategory {
                        category_id,
                        photo_id,
                    })
                }
                None => {
                    let msg = membership_hint(
                        current_category_filter(&for_mark),
                        for_mark.viewer_id.borrow().clone(),
                    );
                    for_mark.hint.set_text(&msg);
                }
            }
        });
        let for_unmark = self.clone();
        self.unmark_category_button.connect_clicked(move |_| {
            let category = current_category_filter(&for_unmark);
            let photo = for_unmark.viewer_id.borrow().clone();
            match membership_target(category, photo) {
                Some((category_id, photo_id)) => {
                    for_unmark.request(VisionRequest::UnmarkPhotoCategory {
                        category_id,
                        photo_id,
                    })
                }
                None => {
                    let msg = membership_hint(
                        current_category_filter(&for_unmark),
                        for_unmark.viewer_id.borrow().clone(),
                    );
                    for_unmark.hint.set_text(&msg);
                }
            }
        });
    }

    pub(crate) fn wire(
        &self,
        grid: gtk4::FlowBox,
        refresh_button: gtk4::Button,
        browse: BrowseButtons,
        more_button: gtk4::Button,
        back_button: gtk4::Button,
    ) {
        self.hint.set_text(&empty_text());
        let for_refresh = self.clone();
        refresh_button.connect_clicked(move |_| {
            for_refresh.request(VisionRequest::Refresh);
        });
        // 浏览模式按钮（重复点击=幂等重取）。
        let for_trash = self.clone();
        browse.trash_button.connect_clicked(move |_| {
            for_trash.request(VisionRequest::BrowseTrash);
        });
        let for_albums = self.clone();
        let albums_button = browse.albums_button.clone();
        albums_button.connect_clicked(move |_| {
            for_albums.request(VisionRequest::BrowseAlbums);
        });
        let for_categories = self.clone();
        let categories_button = browse.categories_button.clone();
        categories_button.connect_clicked(move |_| {
            for_categories.request(VisionRequest::BrowseCategories);
        });
        let for_tags = self.clone();
        let tags_button = browse.tags_button.clone();
        tags_button.connect_clicked(move |_| {
            // 标签按图库归属：当前筛选相册的 id 即 gallery_id（时间线筛选同源）；
            // 无筛选=无图库上下文，显式提示先选相册（禁瞎传空 id 让桥猜）。
            let picked = for_tags
                .filter
                .borrow()
                .clone()
                .filter(|(kind, id, _)| *kind == FilterKind::Album && !id.trim().is_empty())
                .map(|(_, id, _)| id);
            match picked {
                Some(gallery_id) => for_tags.request(VisionRequest::LoadGalleryTags { gallery_id }),
                None => for_tags
                    .hint
                    .set_text("请先点选相册行（标签按图库归属；无筛选=无图库上下文）"),
            }
        });
        let for_clear = self.clone();
        let filter_clear = browse.filter_clear.clone();
        filter_clear.connect_clicked(move |_| {
            for_clear.request(VisionRequest::ClearFilter);
        });
        // 上传入口：FileDialog（GTK 4.10+ 非 deprecated 文件选择；异步 future）
        // 选路 → UploadFile 请求。OS 级选择器不可省（应用内无自造文件树）。
        let for_upload = self.clone();
        let page_root = self.page.clone();
        self.upload_button.connect_clicked(move |_| {
            let dialog = gtk4::FileDialog::new();
            dialog.set_title("选择要上传的图片");
            dialog.set_modal(true);
            let page_for_pick = for_upload.clone();
            let page_root_for_pick = page_root.clone();
            // 父窗=运行时 toplevel（壳层 ApplicationWindow；root() 挂树后才非空）。
            let parent = page_root_for_pick.root().and_downcast::<gtk4::Window>();
            gtk4::glib::spawn_future_local(async move {
                match dialog.open_future(parent.as_ref()).await {
                    Ok(file) => {
                        if let Some(path) = file.path() {
                            page_for_pick.request(VisionRequest::UploadFile {
                                path: path.to_string_lossy().to_string(),
                            });
                        }
                    }
                    Err(error) => {
                        // 用户取消=Error::is_cancelled()？GTK 落 GLibError 取消族；
                        // 一律按「未选择」处理，不进态行噪音。
                        // 取消/关闭（GTK DialogError 取消族）= 未选择，不进态行噪音。
                        let dismissed = error.matches(gtk4::DialogError::Cancelled)
                            || error.matches(gtk4::DialogError::Dismissed);
                        if !dismissed {
                            page_for_pick
                                .upload_status
                                .set_text(&format!("选择文件失败：{error}"));
                            page_for_pick.upload_status.set_visible(true);
                        }
                    }
                }
            });
        });
        // 查看器删除：两步确认（armed 态仅存活于当前查看器会话）。
        let for_delete = self.clone();
        let delete_arm = self.delete_armed.clone();
        let delete_btn = self.viewer_delete.clone();
        self.viewer_delete.connect_clicked(move |_| {
            if !delete_arm.get() {
                delete_arm.set(true);
                delete_btn.set_label(delete_confirm_label(true));
                for_delete
                    .hint
                    .set_text("删除不可撤销（服务端硬删）：再点一次确认");
                return;
            }
            delete_arm.set(false);
            delete_btn.set_label(delete_confirm_label(false));
            let Some(id) = for_delete.viewer_photo_id() else {
                for_delete
                    .hint
                    .set_text("当前查看器无照片 id（异常态，禁删除）");
                return;
            };
            for_delete.request(VisionRequest::DeletePhoto { id });
        });
        // 磁贴点击：child-activated 带 flowbox child → 序号解析 id。
        let page_for_tile = self.clone();
        let tile_ids_for_tile = self.tile_ids.clone();
        grid.connect_child_activated(move |_, child| {
            let index = child.index();
            let ids = tile_ids_for_tile.borrow();
            if let Some(id) = ids.get(index as usize) {
                if page_for_tile.selecting.get() {
                    page_for_tile.toggle_selected(id.as_str());
                } else {
                    page_for_tile.request(VisionRequest::OpenPhoto { id: id.clone() });
                }
            }
        });
        // 浏览行点击：设筛选并回时间线模式（桥负责 تطبيق 筛选重取）。
        let page_for_browse = self.clone();
        let browse_ids_for_row = self.browse_ids.clone();
        self.browse_list.connect_row_activated(move |_, row| {
            let rows = browse_ids_for_row.borrow();
            if let Some((kind, id, label)) = rows.get(row.index() as usize) {
                page_for_browse.request(VisionRequest::SetFilter {
                    kind: *kind,
                    id: id.clone(),
                    label: label.clone(),
                });
            }
        });
        let page_for_more = self.clone();
        more_button.connect_clicked(move |_| {
            if !*page_for_more.exhausted.borrow() {
                page_for_more.request(VisionRequest::LoadMore);
            }
        });
        let page_for_back = self.clone();
        let back_armed = self.delete_armed.clone();
        let back_delete = self.viewer_delete.clone();
        back_button.connect_clicked(move |_| {
            page_for_back.viewer.set_visible(false);
            // 关查看器即复位两步确认（禁留跨照片的已武装态）。
            back_armed.set(false);
            back_delete.set_label(delete_confirm_label(false));
        });
    }
    /// M7-h 批量批接线（多选态切换 + 三项批量操作 + 退出；目标=当前筛选相册）。
    pub(crate) fn wire_batch(&self) {
        let for_mode = self.clone();
        self.select_mode_button.connect_clicked(move |_| {
            let on = !for_mode.selecting.get();
            for_mode.selecting.set(on);
            for_mode.sync_select_mode();
        });
        let for_add = self.clone();
        self.batch_add_button.connect_clicked(move |_| {
            match (current_album_filter(&for_add), for_add.selected_snapshot()) {
                (Some(_), Some(photo_ids)) if !photo_ids.is_empty() => {
                    for_add.request(VisionRequest::BatchAddToAlbum { photo_ids })
                }
                (None, _) => for_add.hint.set_text("请先点选一个相册（相册列表行）"),
                _ => for_add.hint.set_text("选中集为空（先在网格点多选照片）"),
            }
        });
        let for_remove = self.clone();
        self.batch_remove_button.connect_clicked(move |_| {
            match (
                current_album_filter(&for_remove),
                for_remove.selected_snapshot(),
            ) {
                (Some(_), Some(photo_ids)) if !photo_ids.is_empty() => {
                    for_remove.request(VisionRequest::BatchRemoveFromAlbum { photo_ids })
                }
                (None, _) => for_remove.hint.set_text("请先点选一个相册（相册列表行）"),
                _ => for_remove.hint.set_text("选中集为空（先在网格点多选照片）"),
            }
        });
        let for_del = self.clone();
        self.batch_delete_button.connect_clicked(move |_| {
            match for_del.selected_snapshot() {
                Some(photo_ids) if !photo_ids.is_empty() => {
                    // D-VIS-01：服务端硬删不可逆 → 两步确认（再点一次即删）。
                    if for_del.delete_armed.get() {
                        for_del.request(VisionRequest::BatchDeletePhotos { photo_ids });
                        for_del.delete_armed.set(false);
                        for_del.batch_delete_button.set_label("批量删除");
                    } else {
                        for_del.delete_armed.set(true);
                        for_del.batch_delete_button.set_label("再点一次确认删除");
                    }
                }
                _ => for_del.hint.set_text("选中集为空（先在网格点多选照片）"),
            }
        });
        let for_cancel = self.clone();
        let cancel_button = self.batch_cancel_button.clone();
        cancel_button.connect_clicked(move |_| {
            for_cancel.selecting.set(false);
            for_cancel.sync_select_mode();
        });
    }

    // —— 冒烟/测试钩子（无服务端环境驱动页面状态机；生产事件只从 VisionEvent 来）——
}

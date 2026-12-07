// music submodule rule-22 split 2026-12-08
#[allow(unused_imports)]
use super::types::*;
#[allow(unused_imports)]
use crate::pages::{page_header, section};
#[allow(unused_imports)]
use crate::vision::widgets::{clear_listbox, count_listbox_children};
#[allow(unused_imports)]
use gtk4::prelude::*;
#[allow(unused_imports)]
use std::cell::{Cell, RefCell};
#[allow(unused_imports)]
use std::rc::Rc;

impl MusicPage {
    /// 歌单行渲染（label-only 行；点击选中并加载曲目；行序与 row_ids 对齐）。
    pub(crate) fn render_playlist_rows(&self) {
        clear_listbox(&self.track_list);
        self.row_ids.borrow_mut().clear();
        self.favorited.borrow_mut().clear();
        let items = self.playlist_items.borrow().clone();
        for item in &items {
            let row = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
            row.set_margin_start(8);
            row.set_margin_end(8);
            row.set_margin_top(4);
            row.set_margin_bottom(4);
            let label = gtk4::Label::new(Some(&playlist_line(item)));
            label.set_halign(gtk4::Align::Start);
            label.set_hexpand(true);
            label.add_css_class("hermitix-body");
            row.append(&label);
            let list_row = gtk4::ListBoxRow::new();
            list_row.set_selectable(true);
            list_row.set_child(Some(&row));
            self.track_list.append(&list_row);
            self.row_ids.borrow_mut().push(item.id.clone());
        }
    }

    /// 浏览行渲染（艺人/专辑：label-only 行；点击 drill）。
    pub(crate) fn render_browse_rows(&self, lines: Vec<String>) {
        clear_listbox(&self.track_list);
        self.row_ids.borrow_mut().clear();
        self.favorited.borrow_mut().clear();
        for text in &lines {
            let row = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
            row.set_margin_start(8);
            row.set_margin_end(8);
            row.set_margin_top(4);
            row.set_margin_bottom(4);
            let label = gtk4::Label::new(Some(text));
            label.set_halign(gtk4::Align::Start);
            label.set_hexpand(true);
            label.add_css_class("hermitix-body");
            row.append(&label);
            let list_row = gtk4::ListBoxRow::new();
            list_row.set_selectable(true);
            list_row.set_child(Some(&row));
            self.track_list.append(&list_row);
            self.row_ids.borrow_mut().push(text.clone());
        }
    }

    /// 面包屑同步（drill 路径；含已选艺人/专辑名；歌单视图走 playlist_breadcrumb）。
    pub(crate) fn sync_breadcrumb(&self) {
        let view = self.view.get();
        if matches!(view, MusicView::Playlists | MusicView::PlaylistTracks) {
            let playlist = self.selected_playlist_name.borrow().clone();
            self.breadcrumb
                .set_text(&playlist_breadcrumb(view, playlist.as_deref()));
            return;
        }
        let artist = self.selected_artist.borrow().clone();
        let album = self.selected_album.borrow().clone();
        self.breadcrumb
            .set_text(&breadcrumb_text(view, artist.as_deref(), album.as_deref()));
    }

    /// 行渲染（清空重铺；行=文案 + 时长 + 收藏开关钮）。
    pub(crate) fn render_rows(&self, items: Vec<TrackItem>) {
        clear_listbox(&self.track_list);
        self.row_ids.borrow_mut().clear();
        self.favorited.borrow_mut().clear();
        *self.track_titles.borrow_mut() = items
            .iter()
            .map(|it| (it.id.clone(), it.title.clone()))
            .collect();
        for item in &items {
            let row = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
            row.set_margin_start(8);
            row.set_margin_end(8);
            row.set_margin_top(4);
            row.set_margin_bottom(4);
            let label = gtk4::Label::new(Some(&track_line(item)));
            label.set_halign(gtk4::Align::Start);
            label.set_hexpand(true);
            label.add_css_class("hermitix-body");
            let duration = gtk4::Label::new(Some(&duration_text(item.duration_seconds)));
            duration.add_css_class("hermitix-caption");
            let favorite = gtk4::Button::with_label(favorite_label(item.favorited));
            favorite.add_css_class("hermitix-btn-ghost");
            let page_for_fav = self.clone();
            let fav_id = item.id.clone();
            let fav_start = item.favorited;
            favorite.connect_clicked(move |button| {
                let _ = fav_start;
                page_for_fav.request(MusicRequest::ToggleFavorite { id: fav_id.clone() });
                button.set_label(favorite_label(!fav_start));
            });
            row.append(&label);
            row.append(&duration);
            row.append(&favorite);
            let list_row = gtk4::ListBoxRow::new();
            list_row.set_selectable(false);
            list_row.set_child(Some(&row));
            self.track_list.append(&list_row);
            self.row_ids.borrow_mut().push(item.id.clone());
            self.favorited.borrow_mut().push(item.favorited);
        }
    }

    /// 歌词渲染（markup 单标签；活跃行由桥算的索引驱动）。
    pub(crate) fn render_lyrics(&self) {
        let lines = self.lyrics_lines.borrow().clone();
        let markup = lyrics_markup(&lines, self.lyrics_active.get());
        self.lyrics_label.set_markup(&markup);
    }
}

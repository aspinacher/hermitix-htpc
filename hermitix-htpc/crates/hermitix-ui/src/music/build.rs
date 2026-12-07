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
    /// 构建（壳层在栈页装配时调用；接线在 build 内完成）。
    pub(crate) fn build(context: &MusicPageContext) -> Self {
        let (page, hint) = page_header("音乐", "曲库检索 · 收藏（播放后端未接线）", &[]);

        let (card, slot) = section("曲库");
        // 工具行：检索框 + 搜索/收藏/曲目三钮。
        let tools = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
        let search_entry = gtk4::Entry::new();
        search_entry.set_placeholder_text(Some("搜索曲目/艺人/专辑"));
        search_entry.set_hexpand(true);
        let search_button = gtk4::Button::with_label("搜索");
        search_button.add_css_class("hermitix-btn");
        let tracks_button = gtk4::Button::with_label("曲目");
        tracks_button.add_css_class("hermitix-btn-ghost");
        let favorites_button = gtk4::Button::with_label("收藏");
        favorites_button.add_css_class("hermitix-btn-ghost");
        let artists_button = gtk4::Button::with_label("艺人");
        artists_button.add_css_class("hermitix-btn-ghost");
        let playlists_button = gtk4::Button::with_label("歌单");
        playlists_button.add_css_class("hermitix-btn-ghost");
        tools.append(&search_entry);
        tools.append(&search_button);
        tools.append(&tracks_button);
        tools.append(&favorites_button);
        tools.append(&artists_button);
        tools.append(&playlists_button);
        slot.append(&tools);
        // 面包屑（drill 路径；默认=音乐）。
        let breadcrumb = gtk4::Label::new(Some(&breadcrumb_text(MusicView::Tracks, None, None)));
        breadcrumb.set_halign(gtk4::Align::Start);
        breadcrumb.add_css_class("hermitix-caption");
        slot.append(&breadcrumb);

        // 播放传输行（M6-e 第二批：播/暂停/停止 + 态行；mpv 不可用=按钮显式失败）。
        let play_row = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
        play_row.add_css_class("hermitix-media-card");
        let play_button = gtk4::Button::with_label("播放");
        play_button.add_css_class("hermitix-btn");
        let pause_button = gtk4::Button::with_label("暂停");
        pause_button.add_css_class("hermitix-btn-ghost");
        let stop_button = gtk4::Button::with_label("停止");
        stop_button.add_css_class("hermitix-btn-ghost");
        let lyrics_button = gtk4::Button::with_label("歌词");
        lyrics_button.add_css_class("hermitix-btn-ghost");
        play_row.append(&lyrics_button);
        let play_hint = gtk4::Label::new(Some("未播放"));
        play_hint.set_halign(gtk4::Align::Start);
        play_hint.set_hexpand(true);
        play_hint.add_css_class("hermitix-caption");
        play_row.append(&play_button);
        play_row.append(&pause_button);
        play_row.append(&stop_button);
        play_row.append(&play_hint);
        slot.append(&play_row);
        // 歌词面板（默认隐藏；点击歌词钮加载并切换可见）。
        let lyrics_label = gtk4::Label::new(None);
        lyrics_label.set_halign(gtk4::Align::Start);
        lyrics_label.set_vexpand(true);
        lyrics_label.set_wrap(true);
        lyrics_label.add_css_class("hermitix-body");
        lyrics_label.set_visible(false);
        lyrics_label.set_markup("暂无歌词（本地缓存无 LRC）");
        slot.append(&lyrics_label);

        // 歌单工具行（M6-d：名字框 + 四钮；未选歌单/未选曲目由事件反馈引导，不禁用按钮）。
        let playlist_tools = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
        playlist_tools.add_css_class("hermitix-media-card");
        let playlist_name_entry = gtk4::Entry::new();
        playlist_name_entry.set_placeholder_text(Some("新歌单名字"));
        playlist_name_entry.set_hexpand(true);
        let create_button = gtk4::Button::with_label("新建");
        create_button.add_css_class("hermitix-btn");
        let delete_button = gtk4::Button::with_label("删除");
        delete_button.add_css_class("hermitix-btn-ghost");
        let add_button = gtk4::Button::with_label("加入歌单");
        add_button.add_css_class("hermitix-btn-ghost");
        let remove_button = gtk4::Button::with_label("移出歌单");
        remove_button.add_css_class("hermitix-btn-ghost");
        playlist_tools.append(&playlist_name_entry);
        playlist_tools.append(&create_button);
        playlist_tools.append(&delete_button);
        playlist_tools.append(&add_button);
        playlist_tools.append(&remove_button);
        slot.append(&playlist_tools);

        let count_label = gtk4::Label::new(Some(&search_empty_text("")));
        count_label.set_halign(gtk4::Align::Start);
        count_label.add_css_class("hermitix-caption");
        let track_list = gtk4::ListBox::new();
        track_list.add_css_class("hermitix-list");
        track_list.set_vexpand(true);
        slot.append(&count_label);
        slot.append(&track_list);
        page.append(&card);

        let handle = Self {
            page,
            search_entry: search_entry.clone(),
            search_button: search_button.clone(),
            favorites_button: favorites_button.clone(),
            tracks_button: tracks_button.clone(),
            artists_button: artists_button.clone(),
            breadcrumb: breadcrumb.clone(),
            track_list: track_list.clone(),
            count_label: count_label.clone(),
            hint: hint.clone(),
            row_ids: Rc::new(RefCell::new(Vec::new())),
            view: Rc::new(std::cell::Cell::new(MusicView::Tracks)),
            favorited: Rc::new(RefCell::new(Vec::new())),
            selected_artist: Rc::new(RefCell::new(None)),
            selected_album: Rc::new(RefCell::new(None)),
            artist_items: Rc::new(RefCell::new(Vec::new())),
            album_items: Rc::new(RefCell::new(Vec::new())),
            playlists_button: playlists_button.clone(),
            lyrics_button: lyrics_button.clone(),
            lyrics_label: lyrics_label.clone(),
            lyrics_visible: Rc::new(std::cell::Cell::new(false)),
            lyrics_lines: Rc::new(RefCell::new(Vec::new())),
            lyrics_active: Rc::new(std::cell::Cell::new(None)),
            play_button: play_button.clone(),
            pause_button: pause_button.clone(),
            stop_button: stop_button.clone(),
            play_hint: play_hint.clone(),
            playlist_name_entry: playlist_name_entry.clone(),
            create_button: create_button.clone(),
            delete_button: delete_button.clone(),
            add_button: add_button.clone(),
            remove_button: remove_button.clone(),
            playlist_items: Rc::new(RefCell::new(Vec::new())),
            selected_playlist: Rc::new(RefCell::new(None)),
            selected_playlist_name: Rc::new(RefCell::new(None)),
            selected_track: Rc::new(RefCell::new(None)),
            playing: Rc::new(std::cell::Cell::new(false)),
            playing_track: Rc::new(RefCell::new(None)),
            now_playing_title: Rc::new(RefCell::new(None)),
            last_position_ms: Rc::new(std::cell::Cell::new(0)),
            track_titles: Rc::new(RefCell::new(Vec::new())),
            context: context.clone(),
        };
        handle.wire();
        handle
    }
}

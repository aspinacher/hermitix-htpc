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
    /// 信号接线（搜索回车/按钮 + 模式切换）。
    pub(crate) fn wire(&self) {
        let for_search_button = self.clone();
        let entry_for_button = self.search_entry.clone();
        self.search_button.connect_clicked(move |_| {
            for_search_button.request(MusicRequest::Search {
                q: entry_for_button.text().to_string(),
            });
        });
        let for_search_enter = self.clone();
        self.search_entry.connect_activate(move |entry| {
            for_search_enter.request(MusicRequest::Search {
                q: entry.text().to_string(),
            });
        });
        let for_tracks = self.clone();
        self.tracks_button.connect_clicked(move |_| {
            for_tracks.request(MusicRequest::Search {
                q: for_tracks.search_entry.text().to_string(),
            });
        });
        let _ = for_tracks;
        let for_favorites = self.clone();
        self.favorites_button.connect_clicked(move |_| {
            for_favorites.request(MusicRequest::LoadFavorites);
        });
        let for_artists = self.clone();
        self.artists_button.connect_clicked(move |_| {
            for_artists.request(MusicRequest::BrowseArtists);
        });
        // —— M6-d 歌单批接线 ——
        let for_playlists = self.clone();
        self.playlists_button.connect_clicked(move |_| {
            for_playlists.request(MusicRequest::LoadPlaylists);
        });
        let for_create = self.clone();
        let entry_for_create = self.playlist_name_entry.clone();
        self.create_button.connect_clicked(move |_| {
            let name = entry_for_create.text().to_string();
            match playlist_name_guard(&name) {
                Some(name) => for_create.request(MusicRequest::CreatePlaylist { name }),
                None => for_create.hint.set_text("歌单名不能为空（未发起请求）"),
            }
        });
        let for_delete = self.clone();
        self.delete_button.connect_clicked(move |_| {
            let selected = for_delete.selected_playlist.borrow().clone();
            match selected {
                Some(id) => for_delete.request(MusicRequest::DeletePlaylist { id }),
                None => for_delete.hint.set_text("请先点选一个歌单再删除"),
            }
        });
        let for_add = self.clone();
        self.add_button.connect_clicked(move |_| {
            let playlist = for_add.selected_playlist.borrow().clone();
            let track = for_add.selected_track.borrow().clone();
            match (playlist, track) {
                (Some(playlist_id), Some(track_id)) => {
                    for_add.request(MusicRequest::AddPlaylistTrack {
                        playlist_id,
                        track_id,
                    })
                }
                (None, _) => for_add.hint.set_text("请先点选一个歌单"),
                (_, None) => for_add.hint.set_text("请先在曲目列表点选一首歌"),
            }
        });
        // —— M6-e 播放传输接线 ——
        let for_play = self.clone();
        self.play_button
            .connect_clicked(move |_| match for_play.selected_track.borrow().clone() {
                Some(id) => for_play.request(MusicRequest::PlayTrack { id }),
                None => for_play.hint.set_text("请先点选一首歌再播放"),
            });
        let for_pause = self.clone();
        self.pause_button.connect_clicked(move |_| {
            if for_pause.playing.get() {
                for_pause.request(MusicRequest::PausePlayback);
            } else {
                for_pause.request(MusicRequest::ResumePlayback);
            }
        });
        let for_stop = self.clone();
        self.stop_button.connect_clicked(move |_| {
            for_stop.request(MusicRequest::StopPlayback);
        });
        // —— M6-e 小批：歌词面板（点击=加载并切换可见；可见期间 500ms tick 查位置）——
        let for_lyrics = self.clone();
        self.lyrics_button.connect_clicked(move |_| {
            let visible = !for_lyrics.lyrics_visible.get();
            for_lyrics.lyrics_visible.set(visible);
            for_lyrics.lyrics_label.set_visible(visible);
            if visible {
                // 加载目标=在播曲目或当前选中曲目。
                let track = for_lyrics
                    .playing_track
                    .borrow()
                    .clone()
                    .or_else(|| for_lyrics.selected_track.borrow().clone());
                match track {
                    Some(id) => for_lyrics.request(MusicRequest::LoadLyrics { track_id: id }),
                    None => {
                        for_lyrics.lyrics_label.set_markup("请先点选一首歌再开歌词");
                    }
                }
            }
        });
        let ticker = self.clone();
        gtk4::glib::timeout_add_local(std::time::Duration::from_millis(500), move || {
            if ticker.lyrics_visible.get() {
                ticker.request(MusicRequest::QueryPosition);
                gtk4::glib::ControlFlow::Continue
            } else {
                gtk4::glib::ControlFlow::Break
            }
        });
        let for_remove = self.clone();
        self.remove_button.connect_clicked(move |_| {
            let playlist = for_remove.selected_playlist.borrow().clone();
            let track = for_remove.selected_track.borrow().clone();
            match (playlist, track) {
                (Some(playlist_id), Some(track_id)) => {
                    for_remove.request(MusicRequest::RemovePlaylistTrack {
                        playlist_id,
                        track_id,
                    })
                }
                (None, _) => for_remove.hint.set_text("请先点选一个歌单"),
                (_, None) => for_remove.hint.set_text("请先点选要移出的曲目"),
            }
        });
        // 行点击=drill（艺人→专辑；专辑→曲目；曲目行无点击语义，收藏走行内钮）。
        let page_for_row = self.clone();
        self.track_list.connect_row_activated(move |_, row| {
            page_for_row.activate_row(row.index() as usize);
        });
    }

    /// 迷你条代发（壳层控制入口；与页内按钮同一 request 回路，事件仍回本页 apply）。
    pub(crate) fn request_via_mini(&self, request: MusicRequest) {
        self.request(request);
    }

    /// 请求投递（闭包每次产新 sender；app 桥回合主循环）。
    pub(crate) fn request(&self, request: MusicRequest) {
        let (tx, rx) = async_channel::bounded::<MusicEvent>(1);
        (self.context.on_request)(request, tx);
        let page = self.clone();
        gtk4::glib::spawn_future_local(async move {
            while let Ok(event) = rx.recv().await {
                page.apply_event(event);
            }
        });
    }
}

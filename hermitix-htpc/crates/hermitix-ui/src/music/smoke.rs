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

#[allow(dead_code)]
impl MusicPage {
    /// 冒烟注入：曲目清单。
    pub(crate) fn inject_tracks(&self, q: &str, items: Vec<TrackItem>) {
        self.apply_event(MusicEvent::TracksLoaded {
            q: q.to_string(),
            items,
        });
    }

    /// 冒烟注入：收藏清单。
    pub(crate) fn inject_favorites(&self, items: Vec<TrackItem>) {
        self.apply_event(MusicEvent::FavoritesLoaded { items });
    }

    /// 冒烟注入：收藏开关结果。
    pub(crate) fn inject_favorite_toggled(&self, id: &str, favorited: bool) {
        self.apply_event(MusicEvent::FavoriteToggled {
            id: id.to_string(),
            favorited,
        });
    }

    /// 冒烟注入：失败回传。
    pub(crate) fn inject_failed(&self, request: &str, message: &str) {
        self.apply_event(MusicEvent::Failed {
            request: request.to_string(),
            message: message.to_string(),
        });
    }

    pub(crate) fn row_count(&self) -> usize {
        count_listbox_children(&self.track_list)
    }

    pub(crate) fn count_text(&self) -> String {
        self.count_label.text().to_string()
    }

    pub(crate) fn feedback_text(&self) -> String {
        self.hint.text().to_string()
    }

    pub(crate) fn mode_is_favorites(&self) -> bool {
        self.view.get() == MusicView::Favorites
    }

    /// 当前视图（冒烟断言 drill 状态用）。
    pub(crate) fn current_view(&self) -> MusicView {
        self.view.get()
    }

    /// 面包屑文案（drill 路径人读）。
    pub(crate) fn breadcrumb(&self) -> String {
        self.breadcrumb.text().to_string()
    }

    /// 冒烟注入：艺人清单。
    pub(crate) fn inject_artists(&self, items: Vec<ArtistItem>) {
        self.apply_event(MusicEvent::ArtistsLoaded { items });
    }

    /// 冒烟注入：专辑清单。
    pub(crate) fn inject_albums(&self, items: Vec<AlbumItem>) {
        self.apply_event(MusicEvent::AlbumsLoaded { items });
    }

    /// 冒烟注入：歌词就绪。
    pub(crate) fn inject_lyrics(&self, lines: Vec<LyricLine>) {
        self.apply_event(MusicEvent::LyricsLoaded { lines });
    }

    /// 冒烟注入：无歌词。
    pub(crate) fn inject_lyrics_unavailable(&self, track_id: &str) {
        self.apply_event(MusicEvent::LyricsUnavailable {
            track_id: track_id.to_string(),
        });
    }

    /// 冒烟注入：播放 tick。
    pub(crate) fn inject_playback_tick(&self, position_ms: i64, active: Option<usize>) {
        self.apply_event(MusicEvent::PlaybackTick {
            position_ms,
            active,
        });
    }

    /// 冒烟驱动：歌词面板可见态。
    /// now-playing 标题（壳层迷你条轮询；None=无播放）。
    pub(crate) fn now_playing_title(&self) -> Option<String> {
        self.now_playing_title.borrow().clone()
    }

    /// 播放中标志（壳层迷你条轮询）。
    pub(crate) fn is_playing(&self) -> bool {
        self.playing.get()
    }

    /// 最近一次播放位置 ms（壳层迷你条轮询）。
    pub(crate) fn last_position_ms(&self) -> i64 {
        self.last_position_ms.get()
    }

    pub(crate) fn lyrics_visible(&self) -> bool {
        self.lyrics_visible.get()
    }

    /// 冒烟注入：歌单清单。
    pub(crate) fn inject_playlists(&self, items: Vec<PlaylistItem>) {
        self.apply_event(MusicEvent::PlaylistsLoaded { items });
    }

    /// 冒烟注入：歌单内曲目。
    pub(crate) fn inject_playlist_tracks(&self, playlist_id: &str, items: Vec<TrackItem>) {
        self.apply_event(MusicEvent::PlaylistTracksLoaded {
            playlist_id: playlist_id.to_string(),
            items,
        });
    }

    /// 冒烟注入：歌单写操作结果。
    pub(crate) fn inject_playlist_mutated(&self, op: &str) {
        self.apply_event(MusicEvent::PlaylistMutated { op: op.to_string() });
    }

    /// 冒烟驱动：当前选中歌单 id（断言删除/加曲前置）。
    pub(crate) fn selected_playlist_id(&self) -> Option<String> {
        self.selected_playlist.borrow().clone()
    }

    /// 冒烟驱动：当前选中曲目 id。
    pub(crate) fn selected_track_id(&self) -> Option<String> {
        self.selected_track.borrow().clone()
    }
}

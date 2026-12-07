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
    /// 事件回合（生产事件只从 MusicEvent 来；冒烟注入同入口）。
    pub(crate) fn apply_event(&self, event: MusicEvent) {
        match event {
            MusicEvent::TracksLoaded { q, items } => {
                // q 前缀 album:=专辑 drill 复用（面包屑保留艺人/专辑段）。
                let view = if q.starts_with("album:") {
                    MusicView::AlbumTracks
                } else {
                    MusicView::Tracks
                };
                self.view.set(view);
                self.sync_breadcrumb();
                self.render_rows(items);
                if self.row_ids.borrow().is_empty() {
                    self.count_label.set_text(&search_empty_text(&q));
                } else {
                    self.count_label
                        .set_text(&format!("共 {} 首", self.row_ids.borrow().len()));
                }
            }
            MusicEvent::FavoritesLoaded { items } => {
                self.view.set(MusicView::Favorites);
                self.render_rows(items);
                if self.row_ids.borrow().is_empty() {
                    self.count_label
                        .set_text("收藏为空（点曲目列表的 ☆ 收藏加入）");
                } else {
                    self.count_label
                        .set_text(&format!("收藏 {} 首", self.row_ids.borrow().len()));
                }
            }
            MusicEvent::ArtistsLoaded { items } => {
                self.view.set(MusicView::Artists);
                *self.artist_items.borrow_mut() = items.clone();
                self.render_browse_rows(items.iter().map(artist_line).collect());
                self.sync_breadcrumb();
                if self.row_ids.borrow().is_empty() {
                    self.count_label.set_text("暂无艺人（点刷新重试）");
                } else {
                    self.count_label
                        .set_text(&format!("共 {} 位艺人", self.row_ids.borrow().len()));
                }
            }
            MusicEvent::AlbumsLoaded { items } => {
                self.view.set(MusicView::Albums);
                *self.album_items.borrow_mut() = items.clone();
                self.render_browse_rows(items.iter().map(album_line).collect());
                self.sync_breadcrumb();
                if self.row_ids.borrow().is_empty() {
                    self.count_label
                        .set_text("该艺人下暂无专辑（服务端未扫描或离线旧镜像）");
                } else {
                    self.count_label
                        .set_text(&format!("共 {} 张专辑", self.row_ids.borrow().len()));
                }
            }
            MusicEvent::FavoriteToggled { id, favorited } => {
                let mut flags = self.favorited.borrow_mut();
                let ids = self.row_ids.borrow();
                if let Some(index) = ids.iter().position(|row| row == &id) {
                    if let Some(flag) = flags.get_mut(index) {
                        *flag = favorited;
                    }
                }
                drop(flags);
                drop(ids);
                self.hint.set_text(if favorited {
                    "已加入收藏（本地累积先行，在线 ack 尽力）"
                } else {
                    "已取消收藏（本地累积先行，在线 ack 尽力）"
                });
            }
            MusicEvent::PlaylistsLoaded { items } => {
                self.view.set(MusicView::Playlists);
                *self.playlist_items.borrow_mut() = items;
                self.render_playlist_rows();
                self.sync_breadcrumb();
                let n = self.row_ids.borrow().len();
                self.count_label.set_text(&playlist_count_text(n));
            }
            MusicEvent::PlaylistTracksLoaded { playlist_id, items } => {
                self.view.set(MusicView::PlaylistTracks);
                *self.selected_playlist.borrow_mut() = Some(playlist_id);
                self.render_rows(items);
                self.sync_breadcrumb();
                if self.row_ids.borrow().is_empty() {
                    self.count_label
                        .set_text("歌单为空（在曲目列表点选歌曲后加入）");
                } else {
                    self.count_label
                        .set_text(&format!("歌单 {} 首", self.row_ids.borrow().len()));
                }
            }
            MusicEvent::PlaylistMutated { op } => {
                // 写后按当前视图自动回载（本地累积态即时反映；D-MUS-03 结果照呈现）。
                self.hint.set_text(&playlist_mutated_hint(&op));
                match self.view.get() {
                    MusicView::Playlists => self.request(MusicRequest::LoadPlaylists),
                    MusicView::PlaylistTracks => {
                        if let Some(playlist_id) = self.selected_playlist.borrow().clone() {
                            self.request(MusicRequest::LoadPlaylistTracks { playlist_id });
                        }
                    }
                    _ => self.request(MusicRequest::LoadPlaylists),
                }
            }
            MusicEvent::GuardNotice { degraded, reason } => {
                // 降级/恢复都必须通知用户，禁静默（05 §4.1 MED-18 正解第三条）。
                self.hint.set_text(&if degraded {
                    format!("音频互斥：{reason}（降级共享续播，不静默）")
                } else {
                    "音频互斥：已恢复独占".to_string()
                });
            }
            MusicEvent::PlaybackState { playing, track_id } => {
                self.playing.set(playing);
                *self.playing_track.borrow_mut() = track_id.clone();
                self.play_hint
                    .set_text(&playback_state_text(playing, track_id.as_deref()));
                self.pause_button
                    .set_label(if playing { "暂停" } else { "继续" });
                if !playing {
                    // 停止/暂停后活跃行清空（停后不残留高亮）。
                    self.lyrics_active.set(None);
                }
                // 迷你条 now-playing 标题解析（id→标题查缓存；未命中回落 id 原样）。
                *self.now_playing_title.borrow_mut() = track_id.as_ref().map(|id| {
                    self.track_titles
                        .borrow()
                        .iter()
                        .find(|(tid, _)| tid == id)
                        .map(|(_, title)| title.clone())
                        .unwrap_or_else(|| id.clone())
                });
            }
            MusicEvent::LyricsLoaded { lines } => {
                *self.lyrics_lines.borrow_mut() = lines;
                self.lyrics_active.set(None);
                self.render_lyrics();
            }
            MusicEvent::LyricsUnavailable { track_id } => {
                *self.lyrics_lines.borrow_mut() = Vec::new();
                self.lyrics_active.set(None);
                self.lyrics_label
                    .set_markup(&format!("暂无歌词（{track_id} 本地缓存无 LRC）"));
            }
            MusicEvent::PlaybackTick {
                // position_ms 写入 last_position_ms（壳层迷你条进度文字；活跃行仍由歌词面板独占渲染）。
                position_ms,
                active,
            } => {
                self.last_position_ms.set(position_ms);
                // 面板不可见时不渲染（ticker 已停；双保险）。
                if self.lyrics_visible.get() {
                    self.lyrics_active.set(active);
                    self.render_lyrics();
                }
            }
            MusicEvent::Failed { request, message } => {
                self.hint.set_text(&format!("{request}失败：{message}"));
            }
        }
    }

    /// 行点击 drill（艺人→专辑/专辑→曲目；请求前登记已选名供面包屑）。
    pub(crate) fn activate_row_inner(&self, index: usize) {
        match self.view.get() {
            MusicView::Artists => {
                let item = self.artist_items.borrow().get(index).cloned();
                if let Some(item) = item {
                    *self.selected_artist.borrow_mut() = Some(item.name.clone());
                    *self.selected_album.borrow_mut() = None;
                    self.sync_breadcrumb();
                    self.request(MusicRequest::BrowseAlbums { artist_id: item.id });
                }
            }
            MusicView::Albums => {
                let item = self.album_items.borrow().get(index).cloned();
                if let Some(item) = item {
                    *self.selected_album.borrow_mut() = Some(item.name.clone());
                    self.sync_breadcrumb();
                    self.request(MusicRequest::BrowseAlbumTracks { album_id: item.id });
                }
            }
            MusicView::Playlists => {
                // 行点击=选中歌单并加载其曲目（本地累积态）。
                let item = self.playlist_items.borrow().get(index).cloned();
                if let Some(item) = item {
                    *self.selected_playlist.borrow_mut() = Some(item.id.clone());
                    *self.selected_playlist_name.borrow_mut() = Some(item.name.clone());
                    *self.selected_track.borrow_mut() = None;
                    self.sync_breadcrumb();
                    self.request(MusicRequest::LoadPlaylistTracks {
                        playlist_id: item.id,
                    });
                }
            }
            MusicView::PlaylistTracks => {
                // 行点击=选中曲目（移出歌单的源；无 drill）。
                if let Some(id) = self.row_ids.borrow().get(index).cloned() {
                    *self.selected_track.borrow_mut() = Some(id);
                    self.hint.set_text("已选曲目（点移出歌单移除）");
                }
            }
            // 曲目/收藏行无 drill 语义；行点击=选中（加入歌单的源）。
            MusicView::Tracks | MusicView::Favorites | MusicView::AlbumTracks => {
                if let Some(id) = self.row_ids.borrow().get(index).cloned() {
                    *self.selected_track.borrow_mut() = Some(id);
                    self.hint.set_text("已选曲目（点加入歌单添加）");
                }
            }
        }
    }

    /// 冒烟驱动：点第 index 行收藏钮（经行内按钮信号）。
    pub(crate) fn activate_favorite_row(&self, index: usize) {
        let ids = self.row_ids.borrow();
        if let Some(id) = ids.get(index) {
            self.request(MusicRequest::ToggleFavorite { id: id.clone() });
        }
    }

    /// 冒烟驱动：搜索（q 直灌，不经 Entry）。
    pub(crate) fn activate_search(&self, q: &str) {
        self.request(MusicRequest::Search { q: q.to_string() });
    }

    /// 冒烟驱动：行点击（drill：艺人→专辑/专辑→曲目）。
    pub(crate) fn activate_row(&self, index: usize) {
        self.activate_row_inner(index);
    }

    /// 冒烟驱动：点选歌单行（触发 LoadPlaylistTracks）。
    pub(crate) fn activate_playlist_row(&self, index: usize) {
        self.activate_row_inner(index);
    }
}

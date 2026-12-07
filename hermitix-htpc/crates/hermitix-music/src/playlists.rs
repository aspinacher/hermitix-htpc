//! music playlists（M6-c）：歌单/收藏/队列快照三域业务层。详见子模块头注释（rule-22 split）。

pub mod common;
pub mod favorite;
pub mod playlist;
pub mod queue;
pub mod types;

#[allow(unused_imports)]
pub use common::playlist_from_dto;
#[allow(unused_imports)]
pub use favorite::{add_favorite, remove_favorite};
#[allow(unused_imports)]
pub use playlist::{
    add_playlist_track, create_playlist, delete_playlist, list_playlist_tracks, list_playlists,
    list_shared, refresh_playlists, remove_playlist_track,
};
#[allow(unused_imports)]
pub use queue::{current_track_id, load_queue, save_queue};
#[allow(unused_imports)]
pub use types::{
    AddFavoriteBody, AddTrackBody, CreatePlaylistBody, FavoriteAckDto, PlaylistDto,
    PlaylistTrackAckDto, ENTITY_FAVORITE, ENTITY_PLAYLIST,
};

#[path = "playlists/tests.rs"]
#[cfg(test)]
mod tests;

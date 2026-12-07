//! music library（M6-c 读侧）：艺人/专辑/曲目浏览 + 检索 + 收藏 + 扫库 + items。
//! 详见子模块头注释（rule-22 split）。

pub mod browse;
pub mod common;
pub mod dto;
pub mod favorite;
pub mod scan;
pub mod search;

#[allow(unused_imports)]
pub use browse::{
    browse_album_tracks, browse_albums, browse_artists, refresh_album_tracks, refresh_albums,
    refresh_artists,
};
#[allow(unused_imports)]
pub use common::{current_user_id, db_err, validate_id};
#[allow(unused_imports)]
pub use dto::{
    album_from_dto, artist_from_dto, track_from_dto, AlbumDto, ScanBody, ScanResultDto, TrackDto,
    TrackListDto,
};
#[allow(unused_imports)]
pub use favorite::{list_favorites, refresh_favorites, FavoriteView};
#[allow(unused_imports)]
pub use scan::{get_item, list_items, read_scan_state, scan, ItemRow};
#[allow(unused_imports)]
pub use search::{
    refresh_tracks_search, refresh_tracks_search_with, search_local, SEARCH_PAGE_LIMIT,
};

#[path = "library/tests.rs"]
#[cfg(test)]
mod tests;

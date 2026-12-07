// music playlists types (rule-22 split)
#[allow(unused_imports)]
use serde::{Deserialize, Serialize};

/// sync_outbox 登记实体（ADR 前仅此两实体；无白名单 CHECK，越界实体由同步引擎拒收）。
pub const ENTITY_PLAYLIST: &str = "music_playlist";
pub const ENTITY_FAVORITE: &str = "music_favorite";

// ====== DTO（wire=camelCase 平铺；业务层自备 serde，client 层不识实体） ======

/// Playlist 实体（盘点 §3：`{id,userId,name,createdAt}`；**无 shared/updatedAt wire 字段**——
/// shared=MUS-24 本地列 LWW，不来自服务端，镜像刷新不覆写）。
/// Serialize 派生供 outbox payload 序列化（wire 形态即镜像形态，同 DTO 一套）。
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaylistDto {
    pub id: String,
    #[serde(default)]
    pub user_id: String,
    pub name: String,
    #[serde(default)]
    pub created_at: Option<String>,
}

/// 创建歌单入参（{name}；无 track_ids，服务端 400 on 空白 name）。
#[derive(Debug, Clone, Serialize)]
pub struct CreatePlaylistBody {
    pub name: String,
}

/// 歌单曲目入队 ack（{playlistId,trackId,position}；position=max+1 从 1）。
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaylistTrackAckDto {
    pub playlist_id: String,
    pub track_id: String,
    pub position: i64,
}

/// 入队曲目入参（{trackId}）。
#[derive(Debug, Clone, Serialize)]
pub struct AddTrackBody {
    pub track_id: String,
}

/// 收藏入队 ack（{favorited:true,trackId}；D-LEARN-03 同款 MUS 版非实体 ack）。
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FavoriteAckDto {
    pub favorited: bool,
    pub track_id: String,
}

/// 收藏入队入参（{trackId}）。
#[derive(Debug, Clone, Serialize)]
pub struct AddFavoriteBody {
    pub track_id: String,
}

// ====== DTO → 镜像行 ======

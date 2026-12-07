// music library DTO (rule-22 split)
#[allow(unused_imports)]
use crate::client::{MusicClient, MusicError};
#[allow(unused_imports)]
use crate::db::{
    albums::{self, AlbumRow},
    artists::{self, ArtistRow},
    favorites::{self, FavoriteRow},
    local::{self, ScanRun, ScanStateRow},
    tracks::{self, TrackRow},
};
#[allow(unused_imports)]
use hermitix_net::{Queue, UserInfo};
#[allow(unused_imports)]
use serde::{Deserialize, Serialize};
#[allow(unused_imports)]
use sqlx::SqlitePool;

/// Artist DTO（盘点 §3 artists 行：{id,name,createdAt} 极简；无封面/描述字段 T-MUS-07）。
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArtistDto {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub created_at: Option<String>,
}

/// Album DTO（盘点 §3 albums 行：{id,artistId,name,createdAt}）。
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AlbumDto {
    pub id: String,
    #[serde(default)]
    pub artist_id: String,
    pub name: String,
    #[serde(default)]
    pub created_at: Option<String>,
}

/// Track DTO（盘点 §3 tracks 行：camelCase 平铺；rating/cover_key 服务端不承载→本地列，
/// 不在 DTO 内【04 #17】；favoriteTime 仅 favorites 联查带出态，投影 favorited_at 不落曲目表；
/// durationSeconds 扫描不写入恒缺省 T-MUS-08，时长兜底归 player 模块）。
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrackDto {
    pub id: String,
    #[serde(default)]
    pub album_id: String,
    #[serde(default)]
    pub user_id: String,
    #[serde(default)]
    pub object_key: String,
    #[serde(default)]
    pub file_size: Option<i64>,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub track_no: Option<i64>,
    #[serde(default)]
    pub format: String,
    #[serde(default)]
    pub duration_seconds: Option<i64>,
    #[serde(default)]
    pub artist_name: Option<String>,
    #[serde(default)]
    pub album_name: Option<String>,
    #[serde(default)]
    pub created_at: Option<String>,
    /// favorites 联查带出态（服务端 favorite_time；其余路由缺省）。
    #[serde(default)]
    pub favorite_time: Option<String>,
}

/// tracks GET 回包（{items:[Track…],limit,offset} **无 total**；滚动翻页空批/短批终止）。
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct TrackListDto {
    #[serde(default)]
    pub items: Vec<TrackDto>,
    #[serde(default)]
    pub limit: i64,
    #[serde(default)]
    pub offset: i64,
}

/// scan 请求体（{prefix}；非法 body 服务端 400，本层 Serialize 保证合法 JSON）。
#[derive(Debug, Clone, Serialize)]
pub struct ScanBody {
    pub prefix: String,
}

/// scan 同步回包（MusicScanService.Result{prefix,objects,added,refreshed,skipped}；
/// **非 202 异步态**，与 vision scan 不同构）。
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanResultDto {
    #[serde(default)]
    pub prefix: String,
    #[serde(default)]
    pub objects: i64,
    #[serde(default)]
    pub added: i64,
    #[serde(default)]
    pub refreshed: i64,
    #[serde(default)]
    pub skipped: i64,
}

// ====== DTO → 镜像行（本地不回滚语义，同 vision to_row 家族口径） ======

/// ArtistDto → 镜像行：服务端两列（id/name）+ createdAt 整体覆写；
/// cover_key 本地派生列（T-MUS-07）、deleted/deleted_at 本地 tombstone → 保留既有本地值。
pub fn artist_from_dto(dto: &ArtistDto, existing: Option<&ArtistRow>) -> ArtistRow {
    let mut row = existing.cloned().unwrap_or_else(|| ArtistRow {
        id: dto.id.clone(),
        name: dto.name.clone(),
        cover_key: None,
        created_at: None,
        deleted: false,
        deleted_at: None,
    });
    row.id = dto.id.clone();
    row.name = dto.name.clone();
    row.created_at = dto.created_at.clone();
    row
}

/// AlbumDto → 镜像行：服务端三列整体覆写；cover_key/deleted 本地列保留。
pub fn album_from_dto(dto: &AlbumDto, existing: Option<&AlbumRow>) -> AlbumRow {
    let mut row = existing.cloned().unwrap_or_else(|| AlbumRow {
        id: dto.id.clone(),
        artist_id: dto.artist_id.clone(),
        name: dto.name.clone(),
        cover_key: None,
        created_at: None,
        deleted: false,
        deleted_at: None,
    });
    row.id = dto.id.clone();
    row.artist_id = dto.artist_id.clone();
    row.name = dto.name.clone();
    row.created_at = dto.created_at.clone();
    row
}

/// TrackDto → 镜像行：服务端投影列整体覆写；rating（MUS-04 本地兜底）/cover_key
/// （T-MUS-07 本地派生）/deleted/deleted_at 本地列保留；favoriteTime 不落曲目表
/// （查询带出态 → music_favorites.favorited_at，见 refresh_favorites）。
pub fn track_from_dto(dto: &TrackDto, existing: Option<&TrackRow>) -> TrackRow {
    let mut row = existing.cloned().unwrap_or_else(|| TrackRow {
        id: dto.id.clone(),
        album_id: dto.album_id.clone(),
        user_id: dto.user_id.clone(),
        object_key: dto.object_key.clone(),
        file_size: None,
        title: dto.title.clone(),
        track_no: None,
        format: dto.format.clone(),
        duration_seconds: None,
        artist_name: None,
        album_name: None,
        rating: None,
        cover_key: None,
        created_at: None,
        deleted: false,
        deleted_at: None,
    });
    row.id = dto.id.clone();
    row.album_id = dto.album_id.clone();
    row.user_id = dto.user_id.clone();
    row.object_key = dto.object_key.clone();
    row.file_size = dto.file_size;
    row.title = dto.title.clone();
    row.track_no = dto.track_no;
    row.format = dto.format.clone();
    row.duration_seconds = dto.duration_seconds;
    row.artist_name = dto.artist_name.clone();
    row.album_name = dto.album_name.clone();
    row.created_at = dto.created_at.clone();
    row
}

// ====== 三级浏览（本地优先读 + 服务端镜像刷新；离线可读、重连收敛） ======

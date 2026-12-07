// music library favorites (rule-22 split)
#[allow(unused_imports)]
use super::common::*;
#[allow(unused_imports)]
use super::dto::*;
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

/// 收藏视图（FavoriteRow + 联查曲目镜像；track=None=镜像未拉取/已清，
/// UI 可按 track_id 占位展示不遮挡）。
#[derive(Debug, Clone, PartialEq)]
pub struct FavoriteView {
    pub favorite: FavoriteRow,
    pub track: Option<TrackRow>,
}

/// 收藏镜像刷新（GET /api/music/favorites → data=[Track…] 联查 favorite_time）：
/// 曲目投影入 music_track_cache；favoriteTime 落 music_favorites.favorited_at
/// （缺省落本地 now 串；PK 冲突静默=服务端 countByUser 判重同语义）。
pub async fn refresh_favorites(
    client: &MusicClient,
    pool: &SqlitePool,
) -> Result<usize, MusicError> {
    let user_id = current_user_id(client).await?;
    let dtos: Vec<TrackDto> = client
        .get("/api/music/favorites", Queue::Interactive)
        .await?;
    let mut rows = Vec::with_capacity(dtos.len());
    for dto in &dtos {
        let existing = tracks::get_track(pool, &dto.id).await.map_err(db_err)?;
        rows.push(track_from_dto(dto, existing.as_ref()));
    }
    tracks::upsert_tracks(pool, &rows).await.map_err(db_err)?;
    for dto in &dtos {
        let at = dto.favorite_time.clone().unwrap_or_else(crate::db::now_iso);
        favorites::add(pool, &user_id, &dto.id, &at)
            .await
            .map_err(db_err)?;
    }
    Ok(dtos.len())
}

/// MUS-01 收藏清单（本地优先 + 离线兜底；favorited_at 倒序=服务端 created_at DESC 口径；
/// 逐条联查曲目镜像走 `get_track_visible` 属主读口，D-MUS-01 收藏写模型 per-user 过滤：
/// 他人曲目（收藏行存在但镜像 user_id 不匹配）联查出 None=占位不展示，不越界出内容）。
pub async fn list_favorites(
    client: &MusicClient,
    pool: &SqlitePool,
) -> Result<Vec<FavoriteView>, MusicError> {
    let user_id = current_user_id(client).await?;
    if let Err(e) = refresh_favorites(client, pool).await {
        eprintln!("[music-library] favorites refresh skipped: {e}");
    }
    let favs = favorites::list_by_user(pool, &user_id)
        .await
        .map_err(db_err)?;
    let mut views = Vec::with_capacity(favs.len());
    for favorite in favs {
        let track = tracks::get_track_visible(pool, &user_id, &favorite.track_id)
            .await
            .map_err(db_err)?;
        views.push(FavoriteView { favorite, track });
    }
    Ok(views)
}

// ====== scan（同步返回计数 → music_scan_state 单行投影） ======

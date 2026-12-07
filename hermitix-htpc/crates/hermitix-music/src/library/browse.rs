// music library browse (rule-22 split)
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

/// 艺人镜像刷新（GET /api/music/artists → data=[Artist…] 平铺数组）。
/// 返回 upsert 行数；网络错误上抛（browse 决定离线兜底）。
pub async fn refresh_artists(client: &MusicClient, pool: &SqlitePool) -> Result<usize, MusicError> {
    let dtos: Vec<ArtistDto> = client.get("/api/music/artists", Queue::Interactive).await?;
    let mut rows = Vec::with_capacity(dtos.len());
    for dto in &dtos {
        let existing = artists::get_artist(pool, &dto.id).await.map_err(db_err)?;
        rows.push(artist_from_dto(dto, existing.as_ref()));
    }
    let n = artists::upsert_artists(pool, &rows).await.map_err(db_err)?;
    Ok(n as usize)
}

/// MUS-01 艺人列表（本地优先：先尝试镜像刷新，失败=离线可读本地快照照出）。
/// ORDER BY name=服务端口径（db 仓储保证）。
pub async fn browse_artists(
    client: &MusicClient,
    pool: &SqlitePool,
) -> Result<Vec<ArtistRow>, MusicError> {
    if let Err(e) = refresh_artists(client, pool).await {
        eprintln!("[music-library] artists refresh skipped: {e}");
    }
    artists::list_artists(pool).await.map_err(db_err)
}

/// 艺人下专辑镜像刷新（GET /api/music/artists/{id}/albums；空白 id 本地前置 400 收敛）。
pub async fn refresh_albums(
    client: &MusicClient,
    pool: &SqlitePool,
    artist_id: &str,
) -> Result<usize, MusicError> {
    let artist_id = validate_id(artist_id, "艺人")?;
    let dtos: Vec<AlbumDto> = client
        .get(
            &format!("/api/music/artists/{artist_id}/albums"),
            Queue::Interactive,
        )
        .await?;
    let mut rows = Vec::with_capacity(dtos.len());
    for dto in &dtos {
        let existing = albums::get_album(pool, &dto.id).await.map_err(db_err)?;
        rows.push(album_from_dto(dto, existing.as_ref()));
    }
    let n = albums::upsert_albums(pool, &rows).await.map_err(db_err)?;
    Ok(n as usize)
}

/// MUS-02 艺人下专辑（本地优先 + 离线兜底；ORDER BY name=服务端口径）。
pub async fn browse_albums(
    client: &MusicClient,
    pool: &SqlitePool,
    artist_id: &str,
) -> Result<Vec<AlbumRow>, MusicError> {
    let artist_id = validate_id(artist_id, "艺人")?;
    if let Err(e) = refresh_albums(client, pool, &artist_id).await {
        eprintln!("[music-library] albums refresh skipped: {e}");
    }
    albums::list_albums_by_artist(pool, &artist_id)
        .await
        .map_err(db_err)
}

/// 专辑内曲目镜像刷新（GET /api/music/albums/{id}/tracks；ORDER BY track_no,title）。
pub async fn refresh_album_tracks(
    client: &MusicClient,
    pool: &SqlitePool,
    album_id: &str,
) -> Result<usize, MusicError> {
    let album_id = validate_id(album_id, "专辑")?;
    let dtos: Vec<TrackDto> = client
        .get(
            &format!("/api/music/albums/{album_id}/tracks"),
            Queue::Interactive,
        )
        .await?;
    let mut rows = Vec::with_capacity(dtos.len());
    for dto in &dtos {
        let existing = tracks::get_track(pool, &dto.id).await.map_err(db_err)?;
        rows.push(track_from_dto(dto, existing.as_ref()));
    }
    let n = tracks::upsert_tracks(pool, &rows).await.map_err(db_err)?;
    Ok(n as usize)
}

/// MUS-02 专辑内曲目（本地优先 + 离线兜底；ORDER BY track_no,title=服务端口径）。
/// RT-9：user_id 来自登录会话（current_user_id；未登录→显式失败而非泄漏他人曲目），
/// 本地读口按属主过滤（D-MUS-01）；镜像刷新 write 原语路径不受影响。
pub async fn browse_album_tracks(
    client: &MusicClient,
    pool: &SqlitePool,
    album_id: &str,
) -> Result<Vec<TrackRow>, MusicError> {
    let album_id = validate_id(album_id, "专辑")?;
    let user_id = current_user_id(client).await?;
    if let Err(e) = refresh_album_tracks(client, pool, &album_id).await {
        eprintln!("[music-library] album tracks refresh skipped: {e}");
    }
    tracks::list_by_album(pool, &user_id, &album_id)
        .await
        .map_err(db_err)
}

// ====== q 检索（迁移通道 A：/tracks 分页 upsert；无 total → 空批/短批终止） ======

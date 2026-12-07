// vision albums mapping (rule-22 split)
use super::api::*;
use super::dto::AlbumDto;
use super::dto::*;
use crate::client::{VisionClient, VisionError};
use crate::db;
use sqlx::SqlitePool;

/// AlbumDto → 缓存行（db albums 仓储两列）。
pub fn album_to_row(dto: &AlbumDto) -> db::albums::AlbumRow {
    db::albums::AlbumRow {
        id: dto.id.clone(),
        name: dto.name.clone(),
    }
}

/// 单相册投影落缓存（create/rename 回包同调用 upsert；幂等）。
pub async fn cache_album(pool: &SqlitePool, dto: &AlbumDto) -> Result<(), VisionError> {
    db::albums::upsert_albums(pool, &[album_to_row(dto)])
        .await
        .map_err(db_err)?;
    Ok(())
}

/// 相册整批投影（幂等 upsert；返回缓存行数）。
pub async fn cache_albums(pool: &SqlitePool, dtos: &[AlbumDto]) -> Result<usize, VisionError> {
    let rows: Vec<db::albums::AlbumRow> = dtos.iter().map(album_to_row).collect();
    let n = db::albums::upsert_albums(pool, &rows)
        .await
        .map_err(db_err)?;
    Ok(n as usize)
}

/// 相册读侧同步：服务端拉全量 → 落缓存镜像（返回缓存行数）。
pub async fn sync_albums(client: &VisionClient, pool: &SqlitePool) -> Result<usize, VisionError> {
    let dtos = fetch_albums(client).await?;
    cache_albums(pool, &dtos).await
}

/// 本地相册清单（首帧快照读；缓存投影，服务端为真相）。
pub async fn local_albums(pool: &SqlitePool) -> Result<Vec<db::albums::AlbumRow>, VisionError> {
    db::albums::list_albums(pool).await.map_err(db_err)
}

/// 本地相册照片（photos.album_id 单列投影读；排 deleted、置顶优先）。
pub async fn local_album_photos(
    pool: &SqlitePool,
    album_id: &str,
) -> Result<Vec<db::photos::PhotoBrief>, VisionError> {
    db::photos::list_by_album(pool, album_id)
        .await
        .map_err(db_err)
}

// vision viewer info panel (rule-22 split)
#[allow(unused_imports)]
use super::types::*;
#[allow(unused_imports)]
use crate::client::{VisionClient, VisionError};
#[allow(unused_imports)]
use crate::db;
#[allow(unused_imports)]
use crate::timeline::PhotoDto;
#[allow(unused_imports)]
use hermitix_net::download::{DownloadEngine, DownloadId, DownloadPriority, DownloadTask};
#[allow(unused_imports)]
use hermitix_net::Queue;
#[allow(unused_imports)]
use serde::{Deserialize, Serialize};
#[allow(unused_imports)]
use sqlx::SqlitePool;
#[allow(unused_imports)]
use std::path::Path;
#[allow(unused_imports)]
use std::sync::Arc;

/// 信息面板数据（EXIF 六列 + favorite + 尺寸/拍摄时间；db photos 仓储承接，
/// 服务端不承载 EXIF 详表 T-VIS-04）。
#[derive(Debug, Clone, PartialEq)]
pub struct PhotoInfoPanel {
    pub id: String,
    pub width: Option<i64>,
    pub height: Option<i64>,
    pub file_size: Option<i64>,
    pub format: Option<String>,
    pub taken_at: Option<String>,
    pub camera: Option<String>,
    pub lens: Option<String>,
    pub iso: Option<i64>,
    pub aperture: Option<String>,
    pub shutter: Option<String>,
    pub gps: Option<String>,
    pub favorite: bool,
}

/// 信息面板读（get_photo 全列投影；缓存 miss 返 None=调用方需先 refresh/回源）。
pub async fn load_info_panel(
    pool: &SqlitePool,
    photo_id: &str,
) -> Result<Option<PhotoInfoPanel>, VisionError> {
    let row = db::photos::get_photo(pool, photo_id)
        .await
        .map_err(db_err)?;
    Ok(row.map(|r| PhotoInfoPanel {
        id: r.id,
        width: r.width,
        height: r.height,
        file_size: r.file_size,
        format: r.format,
        taken_at: r.taken_at,
        camera: r.camera,
        lens: r.lens,
        iso: r.iso,
        aperture: r.aperture,
        shutter: r.shutter,
        gps: r.gps,
        favorite: r.favorite,
    }))
}

/// EXIF 六列本地写（VIS-31 客户端本地解析口径，服务端不承载 T-VIS-04；
/// db photos 仓储承接 update_exif）。不存在 id 返 0 行。
pub async fn write_exif_local(
    pool: &SqlitePool,
    photo_id: &str,
    exif: &db::photos::ExifWrite,
) -> Result<u64, VisionError> {
    db::photos::update_exif(pool, photo_id, exif)
        .await
        .map_err(db_err)
}

/// favorite 本地置顶切换（服务端无 favorite 实证、不同步；信息面板即骗 UI 态，
/// db photos 仓储承接 set_favorite）。不存在 id 返 0 行。
pub async fn set_favorite_local(
    pool: &SqlitePool,
    photo_id: &str,
    favorite: bool,
) -> Result<u64, VisionError> {
    db::photos::set_favorite(pool, photo_id, favorite)
        .await
        .map_err(db_err)
}

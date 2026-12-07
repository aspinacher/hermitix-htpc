// music library scan+items (rule-22 split)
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

/// MUS-01 扫库（POST /api/music/scan **同步**回 Result，非 202 异步）：
/// 前置 running → 同步响应后落 idle+五计数+prefix（单行 id=1 覆写，无独立同步对象）；
/// 网络失败回落 idle 并上抛原错（不残留 running 假态）。
pub async fn scan(
    client: &MusicClient,
    pool: &SqlitePool,
    prefix: &str,
) -> Result<ScanResultDto, MusicError> {
    let running = ScanRun {
        status: String::from("running"),
        last_prefix: Some(prefix.to_string()),
        last_objects: None,
        last_added: None,
        last_refreshed: None,
        last_skipped: None,
    };
    local::upsert_scan_state(pool, &running)
        .await
        .map_err(db_err)?;
    let result: ScanResultDto = match client
        .post_json(
            "/api/music/scan",
            &ScanBody {
                prefix: prefix.to_string(),
            },
            Queue::Background,
        )
        .await
    {
        Ok(r) => r,
        Err(e) => {
            let idle = ScanRun {
                status: String::from("idle"),
                last_prefix: Some(prefix.to_string()),
                last_objects: None,
                last_added: None,
                last_refreshed: None,
                last_skipped: None,
            };
            local::upsert_scan_state(pool, &idle)
                .await
                .map_err(db_err)?;
            return Err(e);
        }
    };
    let done = ScanRun {
        status: String::from("idle"),
        last_prefix: Some(result.prefix.clone()),
        last_objects: Some(result.objects),
        last_added: Some(result.added),
        last_refreshed: Some(result.refreshed),
        last_skipped: Some(result.skipped),
    };
    local::upsert_scan_state(pool, &done)
        .await
        .map_err(db_err)?;
    Ok(result)
}

/// 读 scan 单行（未跑过返 None；域级态+最近一次计数，UI 展示源）。
pub async fn read_scan_state(pool: &SqlitePool) -> Result<Option<ScanStateRow>, MusicError> {
    local::read_scan_state(pool).await.map_err(db_err)
}

// ====== items 视图聚合读（COM-04/COM-11 六列契约；源=music_track_cache） ======

/// items 视图行（六列契约定型：id/title/domain/cover_thumb_id/updated_at/deleted；
/// domain 恒 'music'，cover_thumb_id←cover_key 本地派生）。
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct ItemRow {
    pub id: String,
    pub title: String,
    pub domain: String,
    pub cover_thumb_id: Option<String>,
    pub updated_at: String,
    pub deleted: bool,
}

/// items 聚合清单（排 deleted；updated_at 倒序 + id tiebreak；limit/offset 同 tracks 口径）。
pub async fn list_items(
    pool: &SqlitePool,
    limit: i64,
    offset: i64,
) -> Result<Vec<ItemRow>, MusicError> {
    let rows: Vec<ItemRow> = sqlx::query_as(
        "SELECT id, title, domain, cover_thumb_id, updated_at, deleted FROM items \
         WHERE deleted = 0 ORDER BY updated_at DESC, id LIMIT ? OFFSET ?",
    )
    .bind(tracks::clamp_limit(limit))
    .bind(tracks::clamp_offset(offset))
    .fetch_all(pool)
    .await
    .map_err(db_err)?;
    Ok(rows)
}

/// items 单条（含 tombstone 行，供 UI 层兜底；不存在返 None）。
pub async fn get_item(pool: &SqlitePool, id: &str) -> Result<Option<ItemRow>, MusicError> {
    let row: Option<ItemRow> = sqlx::query_as(
        "SELECT id, title, domain, cover_thumb_id, updated_at, deleted FROM items WHERE id = ?",
    )
    .bind(id)
    .fetch_optional(pool)
    .await
    .map_err(db_err)?;
    Ok(row)
}

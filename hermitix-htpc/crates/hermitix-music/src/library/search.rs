// music library search (rule-22 split)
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

/// 检索镜像刷新的分页步长（服务端 clamp 1..500 内；调用方可经 with 入口参数化）。
pub const SEARCH_PAGE_LIMIT: i64 = 100;

/// q 检索镜像刷新（GET /api/music/tracks?q=&limit=&offset= 滚动翻页：
/// 响应无 total → 空批或短批（items.len() < limit）即终止，D-TRACK-01 同款口径；
/// 全库可见无 user_id 过滤，D-MUS-01 照发不过滤）。返回累计 upsert 的 DTO 条数。
pub async fn refresh_tracks_search_with(
    client: &MusicClient,
    pool: &SqlitePool,
    q: &str,
    page_limit: i64,
) -> Result<usize, MusicError> {
    let limit = tracks::clamp_limit(page_limit);
    let limit_s = limit.to_string();
    let mut offset: i64 = 0;
    let mut total: usize = 0;
    loop {
        let offset_s = offset.to_string();
        let page: TrackListDto = client
            .get_query(
                "/api/music/tracks",
                &[("q", q), ("limit", &limit_s), ("offset", &offset_s)],
                Queue::Interactive,
            )
            .await?;
        let n = page.items.len() as i64;
        if n == 0 {
            break; // 空批终止
        }
        let mut rows = Vec::with_capacity(page.items.len());
        for dto in &page.items {
            let existing = tracks::get_track(pool, &dto.id).await.map_err(db_err)?;
            rows.push(track_from_dto(dto, existing.as_ref()));
        }
        tracks::upsert_tracks(pool, &rows).await.map_err(db_err)?;
        total += page.items.len();
        offset += n;
        if n < limit {
            break; // 短批终止（最后一页）
        }
    }
    Ok(total)
}

/// q 检索镜像刷新（默认分页步长 100）。
pub async fn refresh_tracks_search(
    client: &MusicClient,
    pool: &SqlitePool,
    q: &str,
) -> Result<usize, MusicError> {
    refresh_tracks_search_with(client, pool, q, SEARCH_PAGE_LIMIT).await
}

/// MUS-01 本地检索读口（title LIKE '%q%'；limit clamp 1..500 默认 50 + offset；
/// 本地优先：离线亦可检索既有镜像，重连经 refresh_tracks_search 收敛）。
/// RT-9：user_id 由调用方自登录会话提供（读口属主过滤 D-MUS-01——本地镜像不越界
/// 出他人曲目；服务端 /tracks 检索路由仍为全库可见口径，照发不过滤）。
pub async fn search_local(
    pool: &SqlitePool,
    user_id: &str,
    q: &str,
    limit: i64,
    offset: i64,
) -> Result<Vec<TrackRow>, MusicError> {
    tracks::search_tracks(pool, user_id, q, limit, offset)
        .await
        .map_err(db_err)
}

// ====== favorites 读侧（写侧 add/remove + outbox 归 playlists 模块） ======

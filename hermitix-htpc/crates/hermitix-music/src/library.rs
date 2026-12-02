//! music.library：曲库读侧业务模块（MUS-01/02/04，M6-c 派工，stub 预置）。
//!
//! 范围（派工单口径，源=领域细分/音乐领域/契约盘点.md 14 注册路由 + 01 卷 §4.4）：
//! - 三级浏览镜像读：artists → albums → tracks（GET /api/music/artists、/artists/{id}/albums、
//!   /albums/{id}/tracks，data=[…] 平铺数组、ORDER BY name / track_no,title、空白 id→400）；
//! - q 检索：GET /api/music/tracks（limit 默认 50 clamp 1..500、offset 默认 0、无 total，
//!   滚动翻页以空批/短批终止 D-TRACK-01 同款口径）；search 全库可见无 user_id 过滤（D-MUS-01 照发）；
//! - favorites：GET /api/music/favorites（联查 favorite_time ORDER BY created_at DESC）；
//! - scan：POST /api/music/scan **同步**回 {prefix,objects,added,refreshed,skipped}（非 202 异步；
//!   与 vision {paths?}→{started} 不同构，投影写入 music_scan_state 单行表）；
//! - items 视图聚合读口（COM-04/11 六列契约）。
//!
//! 镜像刷新=迁移通道 A（/tracks 分页 upsert 入 music_track_cache）；本地优先读、
//! 服务端 MySQL+S3=真相（14:26 裁决）。MUS-04 评分/标签 planned 端点不在本模块闭合
//! （rating 本地兜底列 0~5 不由服务端承载，写入口归调用方）。
//! 范本：hermitix-media src/library.rs（M3-b）、hermitix-vision src/timeline.rs（M4-c）。
//!
//! planned 端点（歌词读取/歌单内容读取/重排/rating/tags）：服务端零端点，本模块禁实现、
//! 禁预留死代码，登记归 client/mod.rs 模块头。

use hermitix_net::{Queue, UserInfo};
use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;

use crate::client::{MusicClient, MusicError};
use crate::db::{
    albums::{self, AlbumRow},
    artists::{self, ArtistRow},
    favorites::{self, FavoriteRow},
    local::{self, ScanRun, ScanStateRow},
    tracks::{self, TrackRow},
};

/// db 错误 → MusicError（DB 层失败归一 Internal，透传原文供排障；learn/vision 同口径）。
pub fn db_err(e: sqlx::Error) -> MusicError {
    MusicError::Internal(format!("music db: {e}"))
}

/// 当前登录用户 id（TokenStore 快照=user_id 来源；未登录 → Validation，不透出网络细节）。
pub async fn current_user_id(client: &MusicClient) -> Result<String, MusicError> {
    client
        .tokens()
        .user()
        .await
        .map(|u: UserInfo| u.user_id)
        .ok_or_else(|| MusicError::Validation(String::from("未登录，无法确定用户")))
}

/// 路径 id 本地前置校验（空白 id 服务端 400，盘点 §3；客户端先行收敛省一次必败往返）。
pub fn validate_id(id: &str, what: &str) -> Result<String, MusicError> {
    let trimmed = id.trim();
    if trimmed.is_empty() {
        return Err(MusicError::Validation(format!("{what} id 不能为空")));
    }
    Ok(trimmed.to_string())
}

// ====== DTO（wire=camelCase 平铺；业务层自备 serde，client 层不识实体） ======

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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{favorites, local, run_migrations, tracks};
    use hermitix_net::UserInfo;

    async fn pool() -> SqlitePool {
        let pool = crate::db::connect("sqlite::memory:").await.unwrap();
        run_migrations(&pool).await.unwrap();
        pool
    }

    /// mockito server + 已登录客户端（Bearer 由 TokenStore 注入，mock 不校验令牌；
    /// user_id=u1 供 favorites 的 current_user_id 溯源）。
    async fn logged_client(server: &mockito::Server) -> MusicClient {
        let client = MusicClient::connect(server.url().as_str())
            .await
            .expect("client");
        client
            .tokens()
            .apply(
                String::from("at-test"),
                Some(String::from("rt-test")),
                3600,
                Some(UserInfo {
                    user_id: String::from("u1"),
                    username: String::from("tester"),
                    ..Default::default()
                }),
            )
            .await;
        client
    }

    /// Host 信封（net parse_host_envelope：成功 code="ok"，data=业务体）。
    fn envelope(data: serde_json::Value) -> String {
        serde_json::json!({"code":"ok","message":"","traceId":"t-music","data":data}).to_string()
    }

    fn track_row(id: &str, title: &str) -> tracks::TrackRow {
        tracks::TrackRow {
            id: id.into(),
            album_id: "al1".into(),
            user_id: "u1".into(),
            object_key: format!("music/{id}.mp3"),
            file_size: Some(4096),
            title: title.into(),
            track_no: Some(1),
            format: "mp3".into(),
            duration_seconds: None,
            artist_name: Some("夜鹿".into()),
            album_name: Some("夜行".into()),
            rating: None,
            cover_key: None,
            created_at: Some("2026-10-01T00:00:00.000Z".into()),
            deleted: false,
            deleted_at: None,
        }
    }

    fn artist_dto_json(id: &str, name: &str) -> serde_json::Value {
        serde_json::json!({"id":id,"name":name,"createdAt":"2026-10-01T00:00:00.000Z"})
    }

    fn track_dto_json(id: &str, title: &str) -> serde_json::Value {
        serde_json::json!({
            "id":id,"albumId":"al1","userId":"u1","objectKey":format!("music/{id}.mp3"),
            "fileSize":4096,"title":title,"trackNo":1,"format":"mp3",
            "artistName":"夜鹿","albumName":"夜行","createdAt":"2026-10-01T00:00:00.000Z"
        })
    }

    /// 纯函数：validate_id 空白拒收 + trim 归一（本地前置收敛省必败往返）。
    #[test]
    fn validate_id_rejects_blank_and_trims() {
        assert_eq!(validate_id("  t9 ", "曲目").unwrap(), "t9");
        assert!(matches!(
            validate_id("   ", "曲目"),
            Err(MusicError::Validation(_))
        ));
        assert!(matches!(
            validate_id("", "曲目"),
            Err(MusicError::Validation(_))
        ));
    }

    /// DTO→镜像行：服务端投影列整体覆写；rating/cover_key/deleted 本地列保留既有值
    /// （MUS-04/T-MUS-07/本地 tombstone 不被镜像刷新清除）。
    #[test]
    fn track_from_dto_preserves_local_columns() {
        let mut existing = track_row("t1", "旧标题");
        existing.rating = Some(4);
        existing.cover_key = Some("cover-t1".into());
        existing.deleted = true;
        let dto: TrackDto = serde_json::from_value(track_dto_json("t1", "新标题")).unwrap();
        let row = track_from_dto(&dto, Some(&existing));
        assert_eq!(row.title, "新标题", "服务端列覆写");
        assert_eq!(row.rating, Some(4), "rating 本地兜底列保留");
        assert_eq!(row.cover_key.as_deref(), Some("cover-t1"));
        assert!(row.deleted, "本地 tombstone 保留");
        assert!(row.deleted_at.is_none() || row.deleted_at == existing.deleted_at);
        // 无既有行时以 DTO 建行（本地列缺省）。
        let fresh = track_from_dto(&dto, None);
        assert_eq!(fresh.title, "新标题");
        assert!(fresh.rating.is_none());
        assert!(!fresh.deleted);
    }

    /// ArtistDto/AlbumDto → 镜像行同族口径（cover_key/deleted 本地列保留）。
    #[test]
    fn artist_and_album_from_dto_overwrite_server_columns() {
        let dto: ArtistDto = serde_json::from_value(artist_dto_json("a1", "夜鹿")).unwrap();
        let row = artist_from_dto(&dto, None);
        assert_eq!((row.id.as_str(), row.name.as_str()), ("a1", "夜鹿"));
        assert_eq!(row.created_at.as_deref(), Some("2026-10-01T00:00:00.000Z"));
        assert!(!row.deleted);
        let album: AlbumDto = serde_json::from_value(serde_json::json!({
            "id":"al1","artistId":"a1","name":"夜行","createdAt":null
        }))
        .unwrap();
        let arow = album_from_dto(&album, None);
        assert_eq!(
            (arow.artist_id.as_str(), arow.name.as_str()),
            ("a1", "夜行")
        );
    }

    /// 艺人镜像刷新 + 本地优先读：mock 回 2 条 → upsert 2；browse 先刷后读。
    #[tokio::test]
    async fn refresh_artists_upserts_and_browse_reads_local() {
        let mut server = mockito::Server::new_async().await;
        let m = server
            .mock("GET", "/api/music/artists")
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(envelope(serde_json::json!([
                artist_dto_json("a1", "夜鹿"),
                artist_dto_json("a2", "周迅")
            ])))
            .expect(2) // refresh_artists 一次 + browse_artists 内部再刷新一次
            .create_async()
            .await;
        let client = logged_client(&server).await;
        let p = pool().await;
        assert_eq!(refresh_artists(&client, &p).await.unwrap(), 2);
        let rows = browse_artists(&client, &p).await.unwrap();
        assert_eq!(rows.len(), 2);
        // ORDER BY name 走 SQLite BINARY 字节序（UTF-8：周 E591A8 < 夜 E5A49C），
        // 与音序/笔顺无关——db 仓储 doc 钉死「ORDER BY name=服务端口径」，此处断言执行态。
        assert_eq!(rows[0].name, "周迅");
        assert_eq!(rows[1].name, "夜鹿");
        m.assert_async().await;
    }

    /// 离线兜底：mock 404（刷新失败被跳过）→ browse 仍出本地快照，离线可读。
    #[tokio::test]
    async fn browse_artists_offline_falls_back_to_local() {
        let server = mockito::Server::new_async().await; // 零 mock → 任意请求 404
        let client = logged_client(&server).await;
        let p = pool().await;
        artists::upsert_artists(
            &p,
            &[artist_from_dto(
                &serde_json::from_value::<ArtistDto>(artist_dto_json("a1", "夜鹿")).unwrap(),
                None,
            )],
        )
        .await
        .unwrap();
        let rows = browse_artists(&client, &p).await.unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].name, "夜鹿");
    }

    /// 专辑浏览：空白 artist id 本地前置 Validation（不发请求）；正常路径落镜像读本地。
    #[tokio::test]
    async fn browse_albums_validates_id_then_reads() {
        let mut server = mockito::Server::new_async().await;
        let m = server
            .mock("GET", "/api/music/artists/a1/albums")
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(envelope(serde_json::json!([
                {"id":"al1","artistId":"a1","name":"夜行","createdAt":"2026-10-01T00:00:00.000Z"}
            ])))
            .expect(1)
            .create_async()
            .await;
        let client = logged_client(&server).await;
        let p = pool().await;
        assert!(matches!(
            browse_albums(&client, &p, "  ").await,
            Err(MusicError::Validation(_))
        ));
        let rows = browse_albums(&client, &p, "a1").await.unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].name, "夜行");
        m.assert_async().await;
    }

    /// q 检索滚动翻页：满批续翻、短批终止（无 total，D-TRACK-01 同款）；
    /// 返回累计 DTO 条数；本地 search_local 直接读镜像。
    #[tokio::test]
    async fn search_scrolls_pages_until_short_batch() {
        let mut server = mockito::Server::new_async().await;
        let page1 = server
            .mock("GET", "/api/music/tracks")
            .match_query(mockito::Matcher::AllOf(vec![
                mockito::Matcher::UrlEncoded("offset".into(), "0".into()),
                mockito::Matcher::UrlEncoded("limit".into(), "2".into()),
            ]))
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(envelope(serde_json::json!({
                "items":[track_dto_json("t1","夜行"), track_dto_json("t2","夜灯")],
                "limit":2,"offset":0
            })))
            .expect(1)
            .create_async()
            .await;
        let page2 = server
            .mock("GET", "/api/music/tracks")
            .match_query(mockito::Matcher::AllOf(vec![
                mockito::Matcher::UrlEncoded("offset".into(), "2".into()),
                mockito::Matcher::UrlEncoded("limit".into(), "2".into()),
            ]))
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(envelope(serde_json::json!({
                "items":[track_dto_json("t3","白页")],
                "limit":2,"offset":2
            })))
            .expect(1)
            .create_async()
            .await;
        let client = logged_client(&server).await;
        let p = pool().await;
        assert_eq!(
            refresh_tracks_search_with(&client, &p, "夜", 2)
                .await
                .unwrap(),
            3
        );
        let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM music_track_cache")
            .fetch_one(&p)
            .await
            .unwrap();
        assert_eq!(n, 3);
        // 本地检索读口（离线亦可检索既有镜像；user_id 属主过滤 D-MUS-01）。
        let hits = search_local(&p, "u1", "夜", 10, 0).await.unwrap();
        assert_eq!(hits.len(), 2);
        page1.assert_async().await;
        page2.assert_async().await;
    }

    /// 收藏刷新：favoriteTime → music_favorites.favorited_at（缺省落本地 now 串）；
    /// 清单联查曲目镜像；离线兜底仍出本地收藏。
    #[tokio::test]
    async fn favorites_refresh_and_list_with_offline_fallback() {
        let mut server = mockito::Server::new_async().await;
        let m = server
            .mock("GET", "/api/music/favorites")
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(envelope(serde_json::json!([
                {"id":"t1","albumId":"al1","userId":"u1","objectKey":"music/t1.mp3",
                 "fileSize":4096,"title":"夜行","trackNo":1,"format":"mp3",
                 "favoriteTime":"2026-11-01T09:00:00.000Z"}
            ])))
            .expect(1)
            .create_async()
            .await;
        let client = logged_client(&server).await;
        let p = pool().await;
        let views = list_favorites(&client, &p).await.unwrap();
        assert_eq!(views.len(), 1);
        assert_eq!(views[0].track.as_ref().unwrap().title, "夜行");
        assert_eq!(views[0].favorite.favorited_at, "2026-11-01T09:00:00.000Z");
        m.assert_async().await;

        // 离线：另起无 mock server（404）→ 刷新跳过，本地收藏行仍在。
        let offline = mockito::Server::new_async().await;
        let client2 = logged_client(&offline).await;
        let views2 = list_favorites(&client2, &p).await.unwrap();
        assert_eq!(views2.len(), 1);
        assert_eq!(views2[0].favorite.track_id, "t1");
        // RT-9：曲目镜像属主变更（服务端 ownership 转移）→ 联查走 visible 读口，
        // 他人曲目不越界带出（None=占位，UI 侧按 track_id 兜底展示）。
        sqlx::query("UPDATE music_track_cache SET user_id = 'u2' WHERE id = 't1'")
            .execute(&p)
            .await
            .unwrap();
        let views3 = list_favorites(&client2, &p).await.unwrap();
        assert_eq!(views3.len(), 1, "收藏行仍在（per-user  favorites 表）");
        assert!(
            views3[0].track.is_none(),
            "属主已转移的曲目不得联查带出内容"
        );
    }

    /// scan 同步回包 → 单行投影（running→idle+五计数）；失败回落 idle 不残留 running 假态。
    #[tokio::test]
    async fn scan_projects_state_and_recovers_on_failure() {
        let mut server = mockito::Server::new_async().await;
        let m = server
            .mock("POST", "/api/music/scan")
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(envelope(serde_json::json!({
                "prefix":"music/","objects":42,"added":7,"refreshed":3,"skipped":32
            })))
            .expect(1)
            .create_async()
            .await;
        let client = logged_client(&server).await;
        let p = pool().await;
        let result = scan(&client, &p, "music/").await.unwrap();
        assert_eq!((result.objects, result.added, result.skipped), (42, 7, 32));
        let state = read_scan_state(&p).await.unwrap().unwrap();
        assert_eq!(state.status, "idle");
        assert_eq!(state.last_objects, Some(42));
        assert_eq!(state.last_prefix.as_deref(), Some("music/"));
        m.assert_async().await;

        // 失败路径（500）→ Err 上抛 + 状态回落 idle（无残留 running）。
        let bad = server
            .mock("POST", "/api/music/scan")
            .with_status(500)
            .expect(1)
            .create_async()
            .await;
        assert!(scan(&client, &p, "music/").await.is_err());
        let state2 = read_scan_state(&p).await.unwrap().unwrap();
        assert_eq!(state2.status, "idle");
        bad.assert_async().await;
    }

    /// items 视图聚合读口：六列契约定型、排 deleted、updated_at 倒序 + id tiebreak；
    /// get_item 含 tombstone 行供 UI 兜底。
    #[tokio::test]
    async fn items_view_lists_and_gets_including_tombstone() {
        let p = pool().await;
        tracks::upsert_tracks(&p, &[track_row("t1", "夜行"), track_row("t2", "夜灯")])
            .await
            .unwrap();
        let mut tomb = track_row("t3", "白页");
        tomb.deleted = true;
        tracks::upsert_tracks(&p, &[tomb]).await.unwrap();
        let rows = list_items(&p, 10, 0).await.unwrap();
        assert_eq!(rows.len(), 2, "排 deleted");
        assert!(rows.iter().all(|r| r.domain == "music"));
        assert_eq!(rows[0].cover_thumb_id, None);
        let single = get_item(&p, "t3").await.unwrap();
        assert!(single.unwrap().deleted, "tombstone 可读（UI 兜底）");
        assert!(get_item(&p, "nope").await.unwrap().is_none());
    }

    /// 收藏 upsert 幂等（PK 冲突静默）+ 倒序读（favorites::add 直接落库路径）。
    #[tokio::test]
    async fn favorites_repo_pk_conflict_is_silent() {
        let p = pool().await;
        assert_eq!(
            favorites::add(&p, "u1", "t1", "2026-11-01T00:00:00.000Z")
                .await
                .unwrap(),
            1
        );
        assert_eq!(
            favorites::add(&p, "u1", "t1", "2026-11-02T00:00:00.000Z")
                .await
                .unwrap(),
            0
        );
        // 跨用户同一曲目各一行（PK=user_id×track_id）。
        assert_eq!(
            favorites::add(&p, "u2", "t1", "2026-11-01T00:00:00.000Z")
                .await
                .unwrap(),
            1
        );
        let rows = favorites::list_by_user(&p, "u1").await.unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(local::read_scan_state(&p).await.unwrap(), None);
    }
}

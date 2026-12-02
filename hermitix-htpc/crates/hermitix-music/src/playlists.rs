//! music.playlists：歌单+运行时队列业务模块（MUS-03/25，M6-c 派工，stub 预置）。
//!
//! 范围（派工单口径，源=契约盘点.md + 01 卷 §4.4/SC-09）：
//! - 持久歌单：GET/POST /api/music/playlists（POST 回 200 Playlist 实体非 201，入参 {name}）、
//!   DELETE /api/music/playlists/{id}（204 无体，服务端级联删曲目、无属主校验 D-MUS-02 照发）；
//! - 歌单曲目：POST /api/music/playlists/{id}/tracks（ack {playlistId,trackId,position}，
//!   position=max+1 从 1、**同一 trackId 可重复入队** D-MUS-03）、
//!   DELETE …/tracks/{trackId}（204 无体，一次删全部同曲目行）；
//! - 运行时队列：MUS-25（Should）本地快照持久化（music_play_queues，items_json 有序数组+
//!   上下文、current_index；纯本地不同步）——与歌单边界=运行时 vs 持久（MED-26 不合并口径）；
//! - 读取端点 planned 前（服务端无 playlist 内容读取端点）=本地累积态为展示源；
//! - 写侧 outbox 同事务红线（§1.5）：歌单/favorite 变更=本地缓存 upsert+sync_outbox enqueue
//!   同一 &mut tx，实体仅 music_playlist/music_favorite（ADR 前仅此两实体）；
//! - MUS-24 家庭共建=shared 列 LWW（updated_at 主比较键），服务端无属主校验照发；
//!   RT-9 本地侧读口/写口一律按 user_id 属主收敛（shared=1 共建面按设计放行），
//!   本地镜像防跨用户污染（非服务端策略覆写）。
//!
//! 范本：hermitix-media src/library.rs 写侧（M3-b 续派）、hermitix-learn src/decks.rs（M5-c）。
//!
//! 写侧时序（本地优先 + §1.5 同事务，双路并存）：
//! - 歌单实体增删=**服务端先行**（歌单实体真相在服务端；本地 id 即服务端 id，离线创建无
//!   本地 id 生成路径——ADR + 同步引擎落地前不臆造客户端 id）：ack/实体回包为镜像源，
//!   同一 &mut tx 内镜像 upsert + sync_outbox enqueue（可对账的持久写意图）；
//! - 歌单曲目增删 + 收藏增删=**本地累积态先行**（读取端点 planned 前展示源）：同一 &mut tx
//!   内本地写 + enqueue，随后在线直写尽力而为（成功清 dirty/确认，失败保留本地累积态、
//!   由未来同步引擎重推——media_mark 先例 M3-c）；
//! - outbox 实体仅 music_playlist/music_favorite（ADR 前仅此两实体）；sync_outbox 无实体
//!   白名单 CHECK（实体由调用方传入，M5 服务端扩展 + ADR 后按 02 §5.5 登记）。
//!
//! client_seq=库内单调计数（tx 内 MAX+1；wire_version 优先取 payload 内 ISO 戳，
//! D-MEDIA-SYNC-01 回落路径）。

use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;

use crate::client::{MusicClient, MusicError};
use crate::db::{
    self, favorites,
    local::{self, QueueRow},
    playlists::{self, PlaylistRow, PlaylistTrackRow},
};
use crate::library::{current_user_id, db_err, validate_id};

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

/// PlaylistDto → 镜像行（服务端四列覆写；shared 本地列保守保留——MUS-24 LWW 归属本地）。
pub fn playlist_from_dto(dto: &PlaylistDto, existing: Option<&PlaylistRow>) -> PlaylistRow {
    let mut row = existing.cloned().unwrap_or_else(|| PlaylistRow {
        id: dto.id.clone(),
        user_id: dto.user_id.clone(),
        name: dto.name.clone(),
        shared: false,
        created_at: None,
        deleted: false,
        deleted_at: None,
    });
    row.id = dto.id.clone();
    row.user_id = dto.user_id.clone();
    row.name = dto.name.clone();
    row.created_at = dto.created_at.clone();
    row
}

// ====== tx 内小件（§1.5 同库同事务支撑） ======

/// tx 内单调 client_seq（MAX+1；空表从 1 起）。
async fn next_client_seq(executor: &mut sqlx::SqliteConnection) -> Result<i64, MusicError> {
    let n: i64 = sqlx::query_scalar("SELECT COALESCE(MAX(client_seq), 0) + 1 FROM sync_outbox")
        .fetch_one(&mut *executor)
        .await
        .map_err(db_err)?;
    Ok(n)
}

/// outbox payload 序列化收口（禁 format! 裸拼 JSON——id 串（服务端实体 id 派生域）
/// 含引号/反斜杠时裸拼产出非法 JSON，同步引擎 from_str 解析失败即静默丢弃该 push
/// 意图；lobby D12 同族：json! 组串对任意字符串做 RFC 8259 转义）。
fn payload_json(value: &serde_json::Value) -> Result<String, MusicError> {
    serde_json::to_string(value).map_err(|e| MusicError::Internal(e.to_string()))
}

/// 同一 &mut tx 内：镜像 upsert + outbox 入队（§1.5 红线一处收口）。
async fn mirror_and_enqueue(
    tx: &mut sqlx::SqliteConnection,
    entity_type: &str,
    entity_id: &str,
    op: &str,
    payload: Option<&str>,
) -> Result<i64, MusicError> {
    let seq = next_client_seq(tx).await?;
    db::enqueue(tx, entity_type, entity_id, op, payload, seq, None)
        .await
        .map_err(db_err)
}

// ====== 读侧（本地优先 + 离线兜底） ======

/// 歌单镜像刷新（GET /api/music/playlists → data=[Playlist…] ORDER BY created_at DESC；
/// shared 本地列不被镜像覆写）。返回 upsert 行数；网络错误上抛（调用方决定兜底）。
pub async fn refresh_playlists(
    client: &MusicClient,
    pool: &SqlitePool,
) -> Result<usize, MusicError> {
    let dtos: Vec<PlaylistDto> = client
        .get("/api/music/playlists", hermitix_net::Queue::Interactive)
        .await?;
    let mut rows = Vec::with_capacity(dtos.len());
    for dto in &dtos {
        let existing = playlists::get_playlist(pool, &dto.id)
            .await
            .map_err(db_err)?;
        rows.push(playlist_from_dto(dto, existing.as_ref()));
    }
    let n = playlists::upsert_playlists(pool, &rows)
        .await
        .map_err(db_err)?;
    Ok(n as usize)
}

/// 我的歌单（本地优先：先刷新，失败=离线可读本地快照；排 deleted；updated_at 倒序）。
pub async fn list_playlists(
    client: &MusicClient,
    pool: &SqlitePool,
    user_id: &str,
) -> Result<Vec<PlaylistRow>, MusicError> {
    if let Err(e) = refresh_playlists(client, pool).await {
        eprintln!("[music-playlists] playlists refresh skipped: {e}");
    }
    playlists::list_playlists(pool, user_id)
        .await
        .map_err(db_err)
}

/// 家庭共建歌单（shared 本地列；LWW 归属本地，服务端无 shared wire 字段）。
pub async fn list_shared(pool: &SqlitePool) -> Result<Vec<PlaylistRow>, MusicError> {
    playlists::list_shared_playlists(pool).await.map_err(db_err)
}

/// 歌单曲目清单（**本地累积态=展示源**：读取端点 planned 前唯一内容视图；
/// position 升序；重复 trackId 各行在册，D-MUS-03 忠实容纳）。
/// RT-9：user_id 属主过滤（shared=1 家庭共建面按设计放行，见 db 仓储）。
pub async fn list_playlist_tracks(
    pool: &SqlitePool,
    user_id: &str,
    playlist_id: &str,
) -> Result<Vec<PlaylistTrackRow>, MusicError> {
    playlists::list_tracks(pool, user_id, playlist_id)
        .await
        .map_err(db_err)
}

// ====== 写侧：歌单实体（服务端先行；镜像+outbox 同事务） ======

/// 创建歌单（POST /api/music/playlists {name} → 200 Playlist 实体非 201）：
/// 服务端先行（实体真相 + id 来源），同一 &mut tx 镜像 upsert + outbox 入队。
/// 失败（400 空白名/网络）→ 上抛，本地零落账（ADR 前不生成客户端 id）。
pub async fn create_playlist(
    client: &MusicClient,
    pool: &SqlitePool,
    name: &str,
) -> Result<PlaylistRow, MusicError> {
    let name = name.trim();
    if name.is_empty() {
        return Err(MusicError::Validation(String::from("歌单名不能为空")));
    }
    let dto: PlaylistDto = client
        .post_json(
            "/api/music/playlists",
            &CreatePlaylistBody {
                name: name.to_string(),
            },
            hermitix_net::Queue::Interactive,
        )
        .await?;
    let payload = serde_json::to_string(&dto).map_err(|e| MusicError::Internal(e.to_string()))?;
    let mut tx = pool.begin().await.map_err(db_err)?;
    let existing = playlists::get_playlist(&mut *tx, &dto.id)
        .await
        .map_err(db_err)?;
    playlists::upsert_playlists(&mut *tx, &[playlist_from_dto(&dto, existing.as_ref())])
        .await
        .map_err(db_err)?;
    mirror_and_enqueue(&mut tx, ENTITY_PLAYLIST, &dto.id, "upsert", Some(&payload)).await?;
    tx.commit().await.map_err(db_err)?;
    playlists::get_playlist(pool, &dto.id)
        .await
        .map_err(db_err)?
        .ok_or_else(|| MusicError::Internal(format!("歌单 {} 落库后回读缺失", dto.id)))
}

/// 删除歌单（DELETE /api/music/playlists/{id} 204 无体；服务端级联删曲目）：
/// 服务端先行；同一 &mut tx 本地 tombstone + outbox delete 入队。
/// D-MUS-02 无属主校验照发（客户端不做越权兜底——服务端行为照实反射）；
/// RT-9：本地 tombstone 按属主收敛（user_id），他人歌单本地不落 tombstone。
pub async fn delete_playlist(
    client: &MusicClient,
    pool: &SqlitePool,
    playlist_id: &str,
) -> Result<(), MusicError> {
    let playlist_id = validate_id(playlist_id, "歌单")?;
    let user_id = current_user_id(client).await?;
    let _: Option<PlaylistDto> = client
        .delete_req(
            &format!("/api/music/playlists/{playlist_id}"),
            hermitix_net::Queue::Interactive,
        )
        .await?;
    let payload = payload_json(&serde_json::json!({"id": playlist_id}))?;
    let mut tx = pool.begin().await.map_err(db_err)?;
    playlists::soft_delete_playlist(&mut *tx, &user_id, &playlist_id)
        .await
        .map_err(db_err)?;
    mirror_and_enqueue(
        &mut tx,
        ENTITY_PLAYLIST,
        &playlist_id,
        "delete",
        Some(&payload),
    )
    .await?;
    tx.commit().await.map_err(db_err)?;
    Ok(())
}

// ====== 写侧：歌单曲目（本地累积先行 + 在线 ack 清 dirty） ======

/// 入队曲目到歌单（本地累积态先行）：同一 &mut tx 插入 dirty 行（position=max+1 从 1，
/// 允许重复 trackId）+ outbox 入队；随后在线 POST 尽力而为——ack 回 {position}，
/// 成功即 clear_dirty；失败（404 歌单/曲目不存在、网络）保留本地行待未来重推
/// （media_mark 先例；本地累积态为展示源）。返回最终 position（在线 ack 或本地值）。
pub async fn add_playlist_track(
    client: &MusicClient,
    pool: &SqlitePool,
    playlist_id: &str,
    track_id: &str,
) -> Result<i64, MusicError> {
    let playlist_id = validate_id(playlist_id, "歌单")?;
    let track_id = validate_id(track_id, "曲目")?;
    let user_id = current_user_id(client).await?;
    let mut tx = pool.begin().await.map_err(db_err)?;
    let row_id = playlists::add_track(&mut *tx, &user_id, &playlist_id, &track_id)
        .await
        .map_err(db_err)?
        .ok_or_else(|| {
            MusicError::Validation(String::from("歌单不存在或不属于当前用户（越权不可见）"))
        })?;
    // 本行 position=刚插入的 max+1（累积态末行即本行）。
    let position = playlists::list_tracks(&mut *tx, &user_id, &playlist_id)
        .await
        .map_err(db_err)?
        .last()
        .map(|r| r.position)
        .unwrap_or(1);
    let payload = payload_json(&serde_json::json!({
        "playlistId": playlist_id,
        "trackId": track_id,
        "position": position
    }))?;
    mirror_and_enqueue(
        &mut tx,
        ENTITY_PLAYLIST,
        &playlist_id,
        "upsert",
        Some(&payload),
    )
    .await?;
    tx.commit().await.map_err(db_err)?;
    // 在线直写尽力而为：ack position 与服务端口径对齐；成功清 dirty。
    match client
        .post_json::<PlaylistTrackAckDto, _>(
            &format!("/api/music/playlists/{playlist_id}/tracks"),
            &AddTrackBody {
                track_id: track_id.clone(),
            },
            hermitix_net::Queue::Interactive,
        )
        .await
    {
        Ok(ack) => {
            if ack.playlist_id == playlist_id && ack.track_id == track_id {
                playlists::clear_dirty(pool, row_id).await.map_err(db_err)?;
                return Ok(ack.position);
            }
            eprintln!("[music-playlists] ack 实体不匹配，保留 dirty 本地行");
            Ok(position)
        }
        Err(e) => {
            eprintln!("[music-playlists] add track online write skipped: {e}");
            Ok(position)
        }
    }
}

/// 移除歌单曲目（一次删全部同 trackId 行，D-MUS-03 删除语义）：本地累积先行，
/// 同一 &mut tx 删行 + outbox delete；随后在线 DELETE 204 尽力而为。
/// 返回本地删除行数（0=累积态本无此行；在线 204 幂等照发）。
pub async fn remove_playlist_track(
    client: &MusicClient,
    pool: &SqlitePool,
    playlist_id: &str,
    track_id: &str,
) -> Result<u64, MusicError> {
    let playlist_id = validate_id(playlist_id, "歌单")?;
    let track_id = validate_id(track_id, "曲目")?;
    let user_id = current_user_id(client).await?;
    let mut tx = pool.begin().await.map_err(db_err)?;
    let removed = playlists::remove_track(&mut *tx, &user_id, &playlist_id, &track_id)
        .await
        .map_err(db_err)?;
    if removed > 0 {
        let payload = payload_json(&serde_json::json!({
            "playlistId": playlist_id,
            "trackId": track_id
        }))?;
        mirror_and_enqueue(
            &mut tx,
            ENTITY_PLAYLIST,
            &playlist_id,
            "delete",
            Some(&payload),
        )
        .await?;
    }
    tx.commit().await.map_err(db_err)?;
    if removed > 0 {
        let _: Option<PlaylistTrackAckDto> = client
            .delete_req(
                &format!("/api/music/playlists/{playlist_id}/tracks/{track_id}"),
                hermitix_net::Queue::Interactive,
            )
            .await?;
    }
    Ok(removed)
}

// ====== 写侧：favorites（归本模块；本地累积先行 + 在线 ack） ======

/// 收藏曲目（POST /api/music/favorites {trackId} → ack {favorited:true,trackId}）：
/// 本地累积先行（tx：music_favorites upsert + outbox music_favorite upsert）；
/// 在线 ack 尽力而为（PK 幂等静默同服务端 countByUser 判重语义）。
pub async fn add_favorite(
    client: &MusicClient,
    pool: &SqlitePool,
    track_id: &str,
) -> Result<FavoriteAckDto, MusicError> {
    let track_id = validate_id(track_id, "曲目")?;
    let user_id = current_user_id(client).await?;
    let at = db::now_iso();
    let mut tx = pool.begin().await.map_err(db_err)?;
    favorites::add(&mut *tx, &user_id, &track_id, &at)
        .await
        .map_err(db_err)?;
    let payload = payload_json(&serde_json::json!({"userId": user_id, "trackId": track_id}))?;
    mirror_and_enqueue(
        &mut tx,
        ENTITY_FAVORITE,
        &track_id,
        "upsert",
        Some(&payload),
    )
    .await?;
    tx.commit().await.map_err(db_err)?;
    let ack: FavoriteAckDto = client
        .post_json(
            "/api/music/favorites",
            &AddFavoriteBody {
                track_id: track_id.clone(),
            },
            hermitix_net::Queue::Interactive,
        )
        .await?;
    Ok(ack)
}

/// 取消收藏（DELETE /api/music/favorites/{trackId} 204 无体）：本地累积先行
/// （tx：本地删行 + outbox music_favorite delete）；在线 DELETE 尽力而为。
/// 返回本地删除行数（0=本未收藏；在线幂等照发）。
pub async fn remove_favorite(
    client: &MusicClient,
    pool: &SqlitePool,
    track_id: &str,
) -> Result<u64, MusicError> {
    let track_id = validate_id(track_id, "曲目")?;
    let user_id = current_user_id(client).await?;
    let mut tx = pool.begin().await.map_err(db_err)?;
    let removed = favorites::remove(&mut *tx, &user_id, &track_id)
        .await
        .map_err(db_err)?;
    if removed > 0 {
        let payload = payload_json(&serde_json::json!({"userId": user_id, "trackId": track_id}))?;
        mirror_and_enqueue(
            &mut tx,
            ENTITY_FAVORITE,
            &track_id,
            "delete",
            Some(&payload),
        )
        .await?;
    }
    tx.commit().await.map_err(db_err)?;
    if removed > 0 {
        let _: Option<FavoriteAckDto> = client
            .delete_req(
                &format!("/api/music/favorites/{track_id}"),
                hermitix_net::Queue::Interactive,
            )
            .await?;
    }
    Ok(removed)
}

// ====== 运行时队列快照（MUS-25；纯本地、不同步、不入 outbox） ======

/// 保存队列快照（有序 track_id 列表 + current_index；单用户单行覆写；
/// 序列化格式契约收在 local::encode_queue_items 一处，调用方不自行拼串）。
pub async fn save_queue(
    pool: &SqlitePool,
    user_id: &str,
    track_ids: &[&str],
    current_index: i64,
) -> Result<(), MusicError> {
    let items_json = local::encode_queue_items(track_ids);
    local::upsert_queue(pool, user_id, Some(&items_json), current_index)
        .await
        .map_err(db_err)?;
    Ok(())
}

/// 读队列快照（items_json 反序列化 + current_index；不存在返 None=无历史队列；
/// items_json 损坏返空表=当作无队列、current_index 保留，不抛错阻断播放器启动）。
pub async fn load_queue(
    pool: &SqlitePool,
    user_id: &str,
) -> Result<Option<(Vec<String>, i64)>, MusicError> {
    match local::load_queue(pool, user_id).await.map_err(db_err)? {
        Some(QueueRow {
            items_json: Some(json),
            current_index,
            ..
        }) => Ok(Some((local::decode_queue_items(&json), current_index))),
        _ => Ok(None),
    }
}

/// 当前曲目 id（队列 + 指针越界收敛 None；播放器启动/断点恢复入口）。
pub fn current_track_id(track_ids: &[String], current_index: i64) -> Option<String> {
    if current_index < 0 {
        return None;
    }
    track_ids.get(usize::try_from(current_index).ok()?).cloned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::run_migrations;
    use hermitix_net::UserInfo;

    async fn pool() -> SqlitePool {
        let pool = crate::db::connect("sqlite::memory:").await.unwrap();
        run_migrations(&pool).await.unwrap();
        pool
    }

    async fn logged_client(server: &mockito::Server) -> MusicClient {
        logged_client_as(server, "u1").await
    }

    /// 任意 user_id 的已登录客户端（Bearer 由 TokenStore 注入，mock 不校验令牌；
    /// 越权回归用 u2 身份打 u1 的私有歌单）。
    async fn logged_client_as(server: &mockito::Server, user_id: &str) -> MusicClient {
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
                    user_id: user_id.into(),
                    username: String::from("tester"),
                    ..Default::default()
                }),
            )
            .await;
        client
    }

    fn envelope(data: serde_json::Value) -> String {
        serde_json::json!({"code":"ok","message":"","traceId":"t-music","data":data}).to_string()
    }

    fn playlist_dto_json(id: &str, name: &str) -> serde_json::Value {
        serde_json::json!({"id":id,"userId":"u1","name":name,"createdAt":"2026-10-01T00:00:00.000Z"})
    }

    fn playlist_row(id: &str, name: &str) -> PlaylistRow {
        PlaylistRow {
            id: id.into(),
            user_id: "u1".into(),
            name: name.into(),
            shared: false,
            created_at: Some("2026-10-01T00:00:00.000Z".into()),
            deleted: false,
            deleted_at: None,
        }
    }

    /// outbox 条目投影（entity_type/entity_id/op/payload/client_seq）。
    async fn outbox_rows(pool: &SqlitePool) -> Vec<(String, String, String, Option<String>, i64)> {
        sqlx::query_as(
            "SELECT entity_type, entity_id, op, payload, client_seq FROM sync_outbox ORDER BY id",
        )
        .fetch_all(pool)
        .await
        .unwrap()
    }

    /// outbox payload 组串收口：id 含 JSON 特殊字符仍产出合法 JSON（D30 回归）。
    #[test]
    fn payload_json_escapes_special_chars() {
        let p = payload_json(&serde_json::json!({"id": "a\"b\\c\n\t", "n": 7})).unwrap();
        let v: serde_json::Value = serde_json::from_str(&p).expect("payload 恒为合法 JSON");
        assert_eq!(v["id"], "a\"b\\c\n\t");
        assert_eq!(v["n"], 7);
    }

    /// 纯函数：DTO→镜像行保留本地 shared 列（MUS-24 LWW 归属本地）。
    #[test]
    fn playlist_from_dto_preserves_local_shared() {
        let mut existing = playlist_row("p1", "旧名");
        existing.shared = true;
        let dto: PlaylistDto = serde_json::from_value(playlist_dto_json("p1", "新名")).unwrap();
        let row = playlist_from_dto(&dto, Some(&existing));
        assert_eq!(row.name, "新名");
        assert!(row.shared, "shared 本地列不被镜像覆写");
        let fresh = playlist_from_dto(&dto, None);
        assert!(!fresh.shared);
    }

    #[test]
    fn current_track_id_bounds_checked() {
        let ids = vec!["t1".to_string(), "t2".to_string()];
        assert_eq!(current_track_id(&ids, 0).as_deref(), Some("t1"));
        assert_eq!(current_track_id(&ids, 1).as_deref(), Some("t2"));
        assert_eq!(current_track_id(&ids, 2), None);
        assert_eq!(current_track_id(&ids, -1), None);
        assert_eq!(current_track_id(&[], 0), None);
    }

    /// 队列快照往返 + 损坏 JSON 容错（不阻断播放器启动）。
    #[tokio::test]
    async fn queue_snapshot_roundtrip_and_corrupt_tolerated() {
        let p = pool().await;
        assert!(load_queue(&p, "u1").await.unwrap().is_none());
        save_queue(&p, "u1", &["t1", "t2", "t1"], 1).await.unwrap();
        let (ids, idx) = load_queue(&p, "u1").await.unwrap().unwrap();
        assert_eq!(ids, vec!["t1", "t2", "t1"]);
        assert_eq!(idx, 1);
        assert_eq!(current_track_id(&ids, idx).as_deref(), Some("t2"));
        // 直接写坏快照 → 解析为空表（decode_queue_items 不抛错），行仍在、
        // current_index 保留：空表即「当作无队列」，不阻断播放器启动。
        sqlx::query("UPDATE music_play_queues SET items_json = 'not-json' WHERE user_id = 'u1'")
            .execute(&p)
            .await
            .unwrap();
        assert_eq!(load_queue(&p, "u1").await.unwrap(), Some((Vec::new(), 1)));
    }

    /// 歌单刷新 + 本地优先：mock 回 1 条 → 镜像落库；离线（零 mock）仍读本地。
    #[tokio::test]
    async fn playlists_refresh_and_offline_local_first() {
        let mut server = mockito::Server::new_async().await;
        let m = server
            .mock("GET", "/api/music/playlists")
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(envelope(serde_json::json!([playlist_dto_json(
                "p1", "夜曲"
            )])))
            .expect(1)
            .create_async()
            .await;
        let client = logged_client(&server).await;
        let p = pool().await;
        let rows = list_playlists(&client, &p, "u1").await.unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].name, "夜曲");
        m.assert_async().await;

        let offline = mockito::Server::new_async().await;
        let client2 = logged_client(&offline).await;
        let rows2 = list_playlists(&client2, &p, "u1").await.unwrap();
        assert_eq!(rows2.len(), 1, "离线兜底读本地");
    }

    /// 创建歌单：POST 200 实体 → 镜像 + outbox upsert 同事务（payload 含实体 JSON）。
    #[tokio::test]
    async fn create_playlist_mirrors_and_enqueues_in_one_tx() {
        let mut server = mockito::Server::new_async().await;
        let m = server
            .mock("POST", "/api/music/playlists")
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(envelope(playlist_dto_json("p9", "新歌单")))
            .expect(1)
            .create_async()
            .await;
        let client = logged_client(&server).await;
        let p = pool().await;
        let row = create_playlist(&client, &p, "  新歌单  ").await.unwrap();
        assert_eq!(row.id, "p9");
        assert_eq!(row.name, "新歌单", "入参 trim 后上送");
        let entries = outbox_rows(&p).await;
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].0, ENTITY_PLAYLIST);
        assert_eq!(entries[0].1, "p9");
        assert_eq!(entries[0].2, "upsert");
        assert!(entries[0]
            .3
            .as_deref()
            .unwrap()
            .contains("\"name\":\"新歌单\""));
        assert_eq!(entries[0].4, 1, "首条 client_seq=1");
        m.assert_async().await;
    }

    /// 创建失败（400）：上抛 + 本地零落账（无镜像行、无 outbox）。
    #[tokio::test]
    async fn create_playlist_rejection_leaves_no_local_trace() {
        let mut server = mockito::Server::new_async().await;
        server
            .mock("POST", "/api/music/playlists")
            .with_status(400)
            .with_header("content-type", "application/json")
            .with_body(envelope(serde_json::Value::Null))
            .expect(1)
            .create_async()
            .await;
        let client = logged_client(&server).await;
        let p = pool().await;
        assert!(
            create_playlist(&client, &p, "").await.is_err(),
            "空白名本地前置拒"
        );
        // 400 信封（服务端拒）：本地不留痕。
        server
            .mock("POST", "/api/music/playlists")
            .with_status(400)
            .expect(1)
            .create_async()
            .await;
        assert!(create_playlist(&client, &p, "坏名").await.is_err());
        let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM music_playlists")
            .fetch_one(&p)
            .await
            .unwrap();
        assert_eq!(n, 0, "服务端拒收后本地零落账");
        assert!(outbox_rows(&p).await.is_empty());
    }

    /// 删除歌单：204 → 本地 tombstone + outbox delete 同事务。
    #[tokio::test]
    async fn delete_playlist_tombstones_and_enqueues_delete() {
        let mut server = mockito::Server::new_async().await;
        server
            .mock("DELETE", "/api/music/playlists/p1")
            .with_status(204)
            .expect(1)
            .create_async()
            .await;
        let client = logged_client(&server).await;
        let p = pool().await;
        playlists::upsert_playlists(&p, &[playlist_row("p1", "夜曲")])
            .await
            .unwrap();
        delete_playlist(&client, &p, "p1").await.unwrap();
        let row = playlists::get_playlist(&p, "p1").await.unwrap().unwrap();
        assert!(row.deleted);
        assert!(row.deleted_at.is_some());
        let rows = playlists::list_playlists(&p, "u1").await.unwrap();
        assert!(rows.is_empty(), "排 deleted");
        let entries = outbox_rows(&p).await;
        assert_eq!(entries[0].2, "delete");
        assert_eq!(entries[0].0, ENTITY_PLAYLIST);
    }

    /// 入队曲目：本地 dirty 行 + outbox upsert 同事务 → 在线 ack {position:1} 清 dirty；
    /// D-MUS-03 重复入队两行 position 1/2。
    #[tokio::test]
    async fn add_playlist_track_local_first_then_ack_clears_dirty() {
        let mut server = mockito::Server::new_async().await;
        let m = server
            .mock("POST", "/api/music/playlists/p1/tracks")
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(envelope(serde_json::json!({
                "playlistId":"p1","trackId":"t1","position":1
            })))
            .expect(1)
            .create_async()
            .await;
        let m2 = server
            .mock("POST", "/api/music/playlists/p1/tracks")
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(envelope(serde_json::json!({
                "playlistId":"p1","trackId":"t1","position":2
            })))
            .expect(1)
            .create_async()
            .await;
        let client = logged_client(&server).await;
        let p = pool().await;
        playlists::upsert_playlists(&p, &[playlist_row("p1", "夜曲")])
            .await
            .unwrap();
        assert_eq!(
            add_playlist_track(&client, &p, "p1", "t1").await.unwrap(),
            1
        );
        assert_eq!(
            add_playlist_track(&client, &p, "p1", "t1").await.unwrap(),
            2
        );
        let rows = list_playlist_tracks(&p, "u1", "p1").await.unwrap();
        assert_eq!(rows.len(), 2, "D-MUS-03 忠实容纳重复行");
        assert_eq!(
            rows.iter().map(|r| r.position).collect::<Vec<_>>(),
            vec![1, 2]
        );
        assert!(rows.iter().all(|r| !r.dirty), "在线 ack 后 dirty 清零");
        // outbox 两条 upsert（实体=歌单），client_seq 单调。
        let entries = outbox_rows(&p).await;
        assert_eq!(entries.len(), 2);
        assert!(entries
            .iter()
            .all(|e| e.0 == ENTITY_PLAYLIST && e.2 == "upsert"));
        assert_eq!(entries[0].4 + 1, entries[1].4, "client_seq 单调递增");
        assert!(entries[0]
            .3
            .as_deref()
            .unwrap()
            .contains("\"trackId\":\"t1\""));
        m.assert_async().await;
        m2.assert_async().await;
    }

    /// 在线写失败（404）：本地 dirty 行保留 + 返回本地 position（未来同步引擎重推）。
    #[tokio::test]
    async fn add_playlist_track_offline_keeps_dirty_local_row() {
        let mut server = mockito::Server::new_async().await;
        server
            .mock("POST", "/api/music/playlists/p1/tracks")
            .with_status(404)
            .expect(1)
            .create_async()
            .await;
        let client = logged_client(&server).await;
        let p = pool().await;
        playlists::upsert_playlists(&p, &[playlist_row("p1", "夜曲")])
            .await
            .unwrap();
        assert_eq!(
            add_playlist_track(&client, &p, "p1", "t9").await.unwrap(),
            1
        );
        let rows = list_playlist_tracks(&p, "u1", "p1").await.unwrap();
        assert_eq!(rows.len(), 1);
        assert!(rows[0].dirty, "离线保留 dirty 待重推");
        assert_eq!(rows[0].track_id, "t9");
    }

    /// RT-9 越权写回归：u2 客户端对 u1 私有歌单 add/remove → 本地前置拒（Validation）、
    /// 零落账（无 dirty 行/无 outbox）、不发在线请求（零 mock 暴露即证）。
    #[tokio::test]
    async fn playlist_track_write_rejects_foreign_playlist_locally() {
        let server = mockito::Server::new_async().await; // 零 mock：任何在线请求即 404
        let client = logged_client_as(&server, "u2").await;
        let p = pool().await;
        playlists::upsert_playlists(&p, &[playlist_row("p1", "夜曲")]) // u1 私有歌单
            .await
            .unwrap();
        assert!(
            matches!(
                add_playlist_track(&client, &p, "p1", "t1").await,
                Err(MusicError::Validation(_))
            ),
            "越权写入本地前置拒（该私有歌单对 u2 不可见）"
        );
        assert!(
            playlists::list_tracks(&p, "u1", "p1")
                .await
                .unwrap()
                .is_empty(),
            "越权写不落本地行"
        );
        assert!(outbox_rows(&p).await.is_empty(), "越权写不入队");
        // remove 同按属主收敛：0 且不发在线请求。
        assert_eq!(
            remove_playlist_track(&client, &p, "p1", "t1")
                .await
                .unwrap(),
            0
        );
        assert!(outbox_rows(&p).await.is_empty());
    }

    /// 移除曲目：一次删全部同 trackId 行（2 行）+ outbox delete + 在线 204。
    #[tokio::test]
    async fn remove_playlist_track_deletes_all_duplicates() {
        let mut server = mockito::Server::new_async().await;
        server
            .mock("DELETE", "/api/music/playlists/p1/tracks/t1")
            .with_status(204)
            .expect(1)
            .create_async()
            .await;
        let client = logged_client(&server).await;
        let p = pool().await;
        playlists::upsert_playlists(&p, &[playlist_row("p1", "夜曲")])
            .await
            .unwrap();
        // 直接灌两行同曲目（绕过在线路径）。
        assert!(playlists::add_track(&p, "u1", "p1", "t1")
            .await
            .unwrap()
            .is_some());
        assert!(playlists::add_track(&p, "u1", "p1", "t1")
            .await
            .unwrap()
            .is_some());
        assert_eq!(
            remove_playlist_track(&client, &p, "p1", "t1")
                .await
                .unwrap(),
            2
        );
        assert!(list_playlist_tracks(&p, "u1", "p1")
            .await
            .unwrap()
            .is_empty());
        let entries = outbox_rows(&p).await;
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].2, "delete");
        // 本地无行 → 0 且不发在线请求（无第二条 mock 佐证）。
        assert_eq!(
            remove_playlist_track(&client, &p, "p1", "t1")
                .await
                .unwrap(),
            0
        );
        assert_eq!(outbox_rows(&p).await.len(), 1, "空删不再入队");
    }

    /// 收藏增删：本地累积 + outbox music_favorite 两实体；在线 ack/204 尽力而为。
    #[tokio::test]
    async fn favorites_write_local_first_with_outbox_entity() {
        let mut server = mockito::Server::new_async().await;
        server
            .mock("POST", "/api/music/favorites")
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(envelope(
                serde_json::json!({"favorited":true,"trackId":"t1"}),
            ))
            .expect(1)
            .create_async()
            .await;
        server
            .mock("DELETE", "/api/music/favorites/t1")
            .with_status(204)
            .expect(1)
            .create_async()
            .await;
        let client = logged_client(&server).await;
        let p = pool().await;
        let ack = add_favorite(&client, &p, "t1").await.unwrap();
        assert!(ack.favorited);
        let favs = favorites::list_by_user(&p, "u1").await.unwrap();
        assert_eq!(favs.len(), 1);
        assert_eq!(favs[0].track_id, "t1");
        let entries = outbox_rows(&p).await;
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].0, ENTITY_FAVORITE);
        assert_eq!(entries[0].2, "upsert");
        // 取消：本地删行 + outbox delete + 在线 204。
        assert_eq!(remove_favorite(&client, &p, "t1").await.unwrap(), 1);
        assert!(favorites::list_by_user(&p, "u1").await.unwrap().is_empty());
        let entries2 = outbox_rows(&p).await;
        assert_eq!(entries2.len(), 2);
        assert_eq!(entries2[1].0, ENTITY_FAVORITE);
        assert_eq!(entries2[1].2, "delete");
    }

    /// 收藏离线写：在线失败不阻断本地累积（favorites::add 已落库）。
    #[tokio::test]
    async fn add_favorite_offline_keeps_local_accumulation() {
        let server = mockito::Server::new_async().await; // 零 mock → 404
        let client = logged_client(&server).await;
        let p = pool().await;
        assert!(
            add_favorite(&client, &p, "t5").await.is_err(),
            "在线 ack 失败上抛"
        );
        assert_eq!(
            favorites::list_by_user(&p, "u1").await.unwrap().len(),
            1,
            "本地累积保留"
        );
        assert_eq!(outbox_rows(&p).await.len(), 1, "outbox 意图持久");
    }

    /// shared 家庭共建读口（本地列；服务端无 shared wire 字段）。
    #[tokio::test]
    async fn list_shared_reads_local_column() {
        let p = pool().await;
        let mut shared = playlist_row("ps", "家庭共建");
        shared.shared = true;
        playlists::upsert_playlists(&p, &[shared, playlist_row("p2", "私有")])
            .await
            .unwrap();
        let rows = list_shared(&p).await.unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, "ps");
    }

    /// §1.5 红线回归：tx 内镜像+outbox 原子性（人为插入失败→整体回滚）。
    /// playlists upsert 触发 CHECK/冲突场景改用 delete 不存在行制造 tx 失败点验证：
    /// 直接构造——enqueue 非法 op 触发 DB CHECK → 已写入的本地行同事务回滚不可见。
    #[tokio::test]
    async fn same_tx_rollback_hides_partial_state() {
        let p = pool().await;
        playlists::upsert_playlists(&p, &[playlist_row("p1", "夜曲")])
            .await
            .unwrap();
        // 手工复刻写路径：本地写 + 非法 op enqueue（DB CHECK 拒）→ 回滚。
        let mut tx = p.begin().await.unwrap();
        let row_id = playlists::add_track(&mut *tx, "u1", "p1", "t1")
            .await
            .unwrap()
            .expect("属主歌单应插得入");
        assert!(row_id > 0);
        // enqueue op='merge' 越界 → CHECK 拒收；随后 commit 必败（tx 已 poisoned）。
        let bad = db::enqueue(&mut *tx, ENTITY_PLAYLIST, "p1", "merge", None, 1, None).await;
        assert!(bad.is_err(), "非法 op 由 DB CHECK 拒收");
        drop(tx); // 未 commit → 回滚（连接归还池时丢弃）
                  // 池上新起读：本地行不可见（tx 回滚），镜像行仍在此前已提交。
        let tracks = playlists::list_tracks(&p, "u1", "p1").await.unwrap();
        assert!(tracks.is_empty(), "未提交 tx 整体回滚");
        assert!(outbox_rows(&p).await.is_empty());
    }
}

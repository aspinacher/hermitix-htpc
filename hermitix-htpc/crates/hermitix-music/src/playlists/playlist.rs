// music playlists api (rule-22 split)
#[allow(unused_imports)]
use super::common::*;
#[allow(unused_imports)]
use super::types::*;
#[allow(unused_imports)]
use crate::client::{MusicClient, MusicError};
#[allow(unused_imports)]
use crate::db::{
    self, favorites,
    local::{self, QueueRow},
    playlists::{self, PlaylistRow, PlaylistTrackRow},
};
#[allow(unused_imports)]
use crate::library::{current_user_id, db_err, validate_id};
#[allow(unused_imports)]
use hermitix_net::Queue;
#[allow(unused_imports)]
use sqlx::SqlitePool;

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

// music favorites (rule-22 split)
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

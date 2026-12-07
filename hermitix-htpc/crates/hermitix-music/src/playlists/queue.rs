// music queue snapshot (rule-22 split)
#[allow(unused_imports)]
use crate::client::MusicError;
#[allow(unused_imports)]
use crate::db::{
    self,
    local::{self, QueueRow},
};
#[allow(unused_imports)]
use crate::library::db_err;
#[allow(unused_imports)]
use sqlx::SqlitePool;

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
